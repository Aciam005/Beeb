use crate::models::BeebError;
use crate::services::process::ProcessManager;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use tokio::task::JoinSet;

#[derive(Default)]
struct GateState {
    closed: bool,
    locks: HashMap<String, Arc<AsyncMutex<()>>>,
}

#[derive(Clone, Default)]
pub struct OperationGate {
    state: Arc<Mutex<GateState>>,
    active: Arc<AtomicUsize>,
}

pub struct OperationGuard {
    _guard: OwnedMutexGuard<()>,
    active: Arc<AtomicUsize>,
}

impl Drop for OperationGuard {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::SeqCst);
    }
}

impl OperationGate {
    fn lock_entry(&self, server_id: &str) -> Arc<AsyncMutex<()>> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state
            .locks
            .entry(server_id.to_string())
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
    }

    fn wrap(&self, guard: OwnedMutexGuard<()>) -> OperationGuard {
        self.active.fetch_add(1, Ordering::SeqCst);
        OperationGuard {
            _guard: guard,
            active: self.active.clone(),
        }
    }

    pub async fn acquire(&self, server_id: &str) -> OperationGuard {
        let lock = self.lock_entry(server_id);
        let guard = lock.lock_owned().await;
        self.wrap(guard)
    }

    pub fn try_acquire(&self, server_id: &str) -> Option<OperationGuard> {
        let lock = {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if state.closed {
                return None;
            }
            state
                .locks
                .entry(server_id.to_string())
                .or_insert_with(|| Arc::new(AsyncMutex::new(())))
                .clone()
        };
        let guard = lock.try_lock_owned().ok()?;
        Some(self.wrap(guard))
    }

    pub fn try_acquire_or_busy(&self, server_id: &str) -> Result<OperationGuard, BeebError> {
        self.try_acquire(server_id)
            .ok_or_else(|| BeebError::ServerBusy {
                id: server_id.to_string(),
            })
    }

    pub fn close(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.closed = true;
    }

    pub fn reopen(&self) {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.closed = false;
    }

    pub fn has_active_operations(&self) -> bool {
        self.active.load(Ordering::SeqCst) > 0
    }

    pub async fn wait_for_idle(&self) {
        loop {
            let locks: Vec<_> = {
                let state = self
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                state.locks.values().cloned().collect()
            };
            let mut guards = Vec::with_capacity(locks.len());
            for lock in &locks {
                guards.push(lock.clone().lock_owned().await);
            }
            let current_count = {
                let state = self
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                state.locks.len()
            };
            if current_count <= guards.len() {
                return;
            }
        }
    }
}

pub async fn graceful_stop_all_gated(
    manager: &ProcessManager,
    gate: &OperationGate,
) -> Result<(), BeebError> {
    let active = manager.active_servers().await;
    let mut tasks = JoinSet::new();
    for server in active {
        let manager = manager.clone();
        let gate = gate.clone();
        tasks.spawn(async move {
            let _guard = gate.acquire(&server.id).await;
            match manager.stop_server(&server.id).await {
                Ok(()) | Err(BeebError::ServerNotRunning { .. }) => None,
                Err(error) => Some(error),
            }
        });
    }

    let mut first_error = None;
    while let Some(result) = tasks.join_next().await {
        let error = match result {
            Ok(error) => error,
            Err(error) => Some(BeebError::ProcessControlFailed {
                server_id: "unknown".to_string(),
                message: format!("Stop task failed: {error}"),
            }),
        };
        if first_error.is_none() {
            first_error = error;
        }
    }
    if let Some(error) = first_error {
        return Err(error);
    }
    if manager.has_active_servers() {
        return Err(BeebError::ProcessControlFailed {
            server_id: "unknown".to_string(),
            message: "One or more servers are still running.".to_string(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn close_blocks_new_operations_and_wait_for_idle_waits_for_active_work() {
        let gate = OperationGate::default();
        let active = gate.try_acquire("a").unwrap();
        assert!(gate.has_active_operations());
        assert!(gate.try_acquire("a").is_none());

        gate.close();
        assert!(gate.try_acquire("b").is_none());
        let waiter_gate = gate.clone();
        let waiter = tokio::spawn(async move {
            waiter_gate.wait_for_idle().await;
        });
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!waiter.is_finished());

        drop(active);
        tokio::time::timeout(Duration::from_secs(1), waiter)
            .await
            .unwrap()
            .unwrap();
        assert!(!gate.has_active_operations());

        gate.reopen();
        assert!(gate.try_acquire("b").is_some());
    }
}
