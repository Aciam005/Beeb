use crate::models::{
    AppSettings, BackupPolicy, BackupSnapshot, BeebError, ConsoleLine, DetectedServerInfo,
    JavaInstallation, ModFolder, ModListing, PlayerAction, PlayersSnapshot, RestoreResult,
    ServerEntry, ServerStatus, ServerStatusEvent, SimpleServerProperties,
};
use crate::services::backups::BackupService;
use crate::services::ops::OperationGate;
use crate::services::process::ProcessManager;
use crate::services::registry::Registry;
use crate::services::{detector, java, mods, players, properties};
use std::path::PathBuf;
use tauri::State;

async fn blocking<T, F>(work: F) -> Result<T, BeebError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, BeebError> + Send + 'static,
{
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| BeebError::Io {
            message: format!("Background task failed: {error}"),
        })?
}

#[tauri::command]
pub fn list_servers(registry: State<'_, Registry>) -> Result<Vec<ServerEntry>, BeebError> {
    Ok(registry.list_servers())
}

#[tauri::command]
pub fn add_server(
    entry: ServerEntry,
    registry: State<'_, Registry>,
) -> Result<ServerEntry, BeebError> {
    registry.add_server(entry)
}

#[tauri::command]
pub fn update_server(
    entry: ServerEntry,
    registry: State<'_, Registry>,
) -> Result<ServerEntry, BeebError> {
    registry.update_server(entry)
}

#[tauri::command]
pub fn reorder_servers(
    ids: Vec<String>,
    registry: State<'_, Registry>,
) -> Result<Vec<ServerEntry>, BeebError> {
    registry.reorder_servers(&ids)
}

#[tauri::command]
pub async fn remove_server(
    server_id: String,
    delete_files: bool,
    registry: State<'_, Registry>,
    manager: State<'_, ProcessManager>,
    gate: State<'_, OperationGate>,
) -> Result<(), BeebError> {
    let _guard = gate.try_acquire_or_busy(&server_id)?;
    let running = manager.status(&server_id).await.is_active();
    registry.remove_server(&server_id, delete_files, |_| running)
}

#[tauri::command]
pub fn get_settings(registry: State<'_, Registry>) -> Result<AppSettings, BeebError> {
    Ok(registry.get_settings())
}

#[tauri::command]
pub fn save_settings(
    settings: AppSettings,
    registry: State<'_, Registry>,
) -> Result<AppSettings, BeebError> {
    registry.save_settings(settings)
}

#[tauri::command]
pub async fn discover_java() -> Result<Vec<JavaInstallation>, BeebError> {
    blocking(|| Ok(java::discover_java())).await
}

#[tauri::command]
pub async fn probe_java(path: PathBuf) -> Result<Option<JavaInstallation>, BeebError> {
    blocking(move || Ok(java::probe_java_at(&path))).await
}

#[tauri::command]
pub async fn detect_server(path: PathBuf) -> Result<DetectedServerInfo, BeebError> {
    blocking(move || detector::detect_server(&path)).await
}

#[tauri::command]
pub async fn start_server(
    server_id: String,
    manager: State<'_, ProcessManager>,
    gate: State<'_, OperationGate>,
) -> Result<(), BeebError> {
    let _guard = gate.try_acquire_or_busy(&server_id)?;
    manager.start_server(&server_id).await
}

#[tauri::command]
pub fn accept_eula(server_id: String, manager: State<'_, ProcessManager>) -> Result<(), BeebError> {
    manager.accept_eula(&server_id)
}

#[tauri::command]
pub async fn stop_server(
    server_id: String,
    manager: State<'_, ProcessManager>,
    gate: State<'_, OperationGate>,
) -> Result<(), BeebError> {
    let _guard = gate.try_acquire_or_busy(&server_id)?;
    manager.stop_server(&server_id).await
}

async fn kill_server_inner(
    server_id: &str,
    manager: &ProcessManager,
    gate: &OperationGate,
) -> Result<(), BeebError> {
    // Force Kill may override a graceful stop that is still holding the per-server gate.
    let _guard = match gate.try_acquire(server_id) {
        Some(guard) => Some(guard),
        None if manager.status(server_id).await == ServerStatus::Stopping => None,
        None => {
            return Err(BeebError::ServerBusy {
                id: server_id.to_string(),
            });
        }
    };
    manager.kill_server(server_id).await
}

#[tauri::command]
pub async fn kill_server(
    server_id: String,
    manager: State<'_, ProcessManager>,
    gate: State<'_, OperationGate>,
) -> Result<(), BeebError> {
    kill_server_inner(&server_id, manager.inner(), gate.inner()).await
}

#[tauri::command]
pub async fn restart_server(
    server_id: String,
    manager: State<'_, ProcessManager>,
    gate: State<'_, OperationGate>,
) -> Result<(), BeebError> {
    let _guard = gate.try_acquire_or_busy(&server_id)?;
    manager.restart_server(&server_id).await
}

#[tauri::command]
pub async fn send_command(
    server_id: String,
    command: String,
    manager: State<'_, ProcessManager>,
) -> Result<(), BeebError> {
    manager.send_command(&server_id, &command).await
}

#[tauri::command]
pub async fn get_server_status(
    server_id: String,
    manager: State<'_, ProcessManager>,
) -> Result<ServerStatus, BeebError> {
    Ok(manager.status(&server_id).await)
}

#[tauri::command]
pub async fn list_server_statuses(
    registry: State<'_, Registry>,
    manager: State<'_, ProcessManager>,
) -> Result<Vec<ServerStatusEvent>, BeebError> {
    let mut statuses = Vec::new();
    for entry in registry.list_servers() {
        statuses.push(ServerStatusEvent {
            status: manager.status(&entry.id).await,
            server_id: entry.id,
        });
    }
    Ok(statuses)
}

#[tauri::command]
pub async fn get_console_tail(
    server_id: String,
    max_lines: usize,
    manager: State<'_, ProcessManager>,
) -> Result<Vec<ConsoleLine>, BeebError> {
    Ok(manager.console_tail(&server_id, max_lines).await)
}

#[tauri::command]
pub async fn read_latest_log(
    server_id: String,
    max_lines: usize,
    manager: State<'_, ProcessManager>,
) -> Result<Vec<ConsoleLine>, BeebError> {
    let manager = manager.inner().clone();
    blocking(move || manager.read_latest_log(&server_id, max_lines)).await
}

#[tauri::command]
pub async fn get_simple_properties(
    server_id: String,
    registry: State<'_, Registry>,
) -> Result<SimpleServerProperties, BeebError> {
    let entry = registry.get_server(&server_id)?;
    let path = entry.root_dir.join("server.properties");
    blocking(move || properties::get_simple_properties(&path)).await
}

#[tauri::command]
pub async fn save_simple_properties(
    server_id: String,
    properties: SimpleServerProperties,
    registry: State<'_, Registry>,
) -> Result<SimpleServerProperties, BeebError> {
    let entry = registry.get_server(&server_id)?;
    let path = entry.root_dir.join("server.properties");
    blocking(move || properties::save_simple_properties(&path, &properties)).await
}

#[tauri::command]
pub async fn get_raw_properties(
    server_id: String,
    registry: State<'_, Registry>,
) -> Result<String, BeebError> {
    let entry = registry.get_server(&server_id)?;
    let path = entry.root_dir.join("server.properties");
    blocking(move || properties::get_raw_properties(&path)).await
}

#[tauri::command]
pub async fn save_raw_properties(
    server_id: String,
    content: String,
    registry: State<'_, Registry>,
) -> Result<(), BeebError> {
    let entry = registry.get_server(&server_id)?;
    let path = entry.root_dir.join("server.properties");
    blocking(move || properties::save_raw_properties(&path, &content)).await
}

#[tauri::command]
pub async fn list_players(
    server_id: String,
    registry: State<'_, Registry>,
    manager: State<'_, ProcessManager>,
) -> Result<PlayersSnapshot, BeebError> {
    let entry = registry.get_server(&server_id)?;
    players::list_players(&entry, &manager).await
}

#[tauri::command]
pub async fn player_action(
    server_id: String,
    action: PlayerAction,
    player_name: String,
    registry: State<'_, Registry>,
    manager: State<'_, ProcessManager>,
) -> Result<PlayersSnapshot, BeebError> {
    let entry = registry.get_server(&server_id)?;
    players::apply_player_action(&entry, &manager, action, &player_name).await
}

#[tauri::command]
pub async fn list_mods(
    server_id: String,
    folder: Option<ModFolder>,
    registry: State<'_, Registry>,
) -> Result<ModListing, BeebError> {
    let entry = registry.get_server(&server_id)?;
    blocking(move || mods::list_mods(&entry, folder)).await
}

#[tauri::command]
pub async fn toggle_mod(
    server_id: String,
    folder: ModFolder,
    file_name: String,
    registry: State<'_, Registry>,
) -> Result<ModListing, BeebError> {
    let entry = registry.get_server(&server_id)?;
    blocking(move || mods::toggle_mod(&entry, folder, &file_name)).await
}

#[tauri::command]
pub async fn install_mod_files(
    server_id: String,
    folder: ModFolder,
    source_paths: Vec<PathBuf>,
    registry: State<'_, Registry>,
) -> Result<ModListing, BeebError> {
    let entry = registry.get_server(&server_id)?;
    blocking(move || mods::install_mod_files(&entry, folder, &source_paths)).await
}

#[tauri::command]
pub async fn delete_mod(
    server_id: String,
    folder: ModFolder,
    file_name: String,
    registry: State<'_, Registry>,
) -> Result<ModListing, BeebError> {
    let entry = registry.get_server(&server_id)?;
    blocking(move || mods::delete_mod(&entry, folder, &file_name)).await
}

#[tauri::command]
pub async fn list_backups(
    server_id: String,
    service: State<'_, BackupService>,
) -> Result<Vec<BackupSnapshot>, BeebError> {
    let service = service.inner().clone();
    blocking(move || service.list_backups(&server_id)).await
}

#[tauri::command]
pub async fn create_backup(
    server_id: String,
    service: State<'_, BackupService>,
) -> Result<BackupSnapshot, BeebError> {
    service.create_backup(&server_id).await
}

#[tauri::command]
pub async fn restore_backup(
    server_id: String,
    file_name: String,
    service: State<'_, BackupService>,
) -> Result<RestoreResult, BeebError> {
    service.restore_backup(&server_id, &file_name).await
}

#[tauri::command]
pub async fn delete_backup(
    server_id: String,
    file_name: String,
    service: State<'_, BackupService>,
) -> Result<(), BeebError> {
    let service = service.inner().clone();
    blocking(move || service.delete_backup(&server_id, &file_name)).await
}

#[tauri::command]
pub fn update_backup_policy(
    server_id: String,
    policy: BackupPolicy,
    registry: State<'_, Registry>,
) -> Result<ServerEntry, BeebError> {
    let mut entry = registry.get_server(&server_id)?;
    entry.backup_policy = policy;
    registry.update_server(entry)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{LaunchTarget, ServerLoader};
    use crate::services::TempDir;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    fn write_ignoring_stop_script(root: &Path) -> PathBuf {
        let (name, body) = if cfg!(windows) {
            (
                "run.bat",
                "@echo off\r\n\
                 echo [12:00:01] [Server thread/INFO]: Done (0.123s)! For help, type \"help\"\r\n\
                 :loop\r\n\
                 set \"line=\"\r\n\
                 set /p \"line=\"\r\n\
                 goto loop\r\n",
            )
        } else {
            (
                "run.sh",
                "#!/bin/sh\n\
                 echo '[12:00:01] [Server thread/INFO]: Done (0.123s)! For help, type \"help\"'\n\
                 while IFS= read -r line; do :; done\n",
            )
        };
        let path = root.join(name);
        fs::write(&path, body).unwrap();
        path
    }

    async fn wait_for_status(manager: &ProcessManager, id: &str, expected: ServerStatus) -> bool {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            if manager.status(id).await == expected {
                return true;
            }
            if tokio::time::Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn force_kill_overrides_the_gate_only_while_stopping() {
        let temp = TempDir::new();
        let registry = Registry::load(temp.path().join("config")).unwrap();
        let manager = ProcessManager::with_stop_timeout(registry.clone(), Duration::from_secs(5));
        let gate = OperationGate::default();
        let root = temp.path().join("stuck server");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("eula.txt"), "eula=true\n").unwrap();
        let script_path = write_ignoring_stop_script(&root);
        let entry = registry
            .add_server(ServerEntry::new(
                "Stuck Server",
                &root,
                LaunchTarget::CustomScript { script_path },
                ServerLoader::Custom,
                None,
            ))
            .unwrap();

        manager.start_server(&entry.id).await.unwrap();
        assert!(wait_for_status(&manager, &entry.id, ServerStatus::Online).await);

        let busy_guard = gate.try_acquire(&entry.id).unwrap();
        assert!(matches!(
            kill_server_inner(&entry.id, &manager, &gate).await,
            Err(BeebError::ServerBusy { .. })
        ));
        drop(busy_guard);

        let stop_manager = manager.clone();
        let stop_gate = gate.clone();
        let stop_id = entry.id.clone();
        let stop_task = tokio::spawn(async move {
            let _guard = stop_gate.try_acquire_or_busy(&stop_id).unwrap();
            stop_manager.stop_server(&stop_id).await
        });
        assert!(wait_for_status(&manager, &entry.id, ServerStatus::Stopping).await);

        let kill_started = tokio::time::Instant::now();
        kill_server_inner(&entry.id, &manager, &gate).await.unwrap();
        assert!(kill_started.elapsed() < Duration::from_secs(5));
        assert!(matches!(stop_task.await.unwrap(), Ok(())));
        assert!(wait_for_status(&manager, &entry.id, ServerStatus::Stopped).await);
        assert!(!manager.has_active_servers());
        assert!(gate.try_acquire(&entry.id).is_some());
    }
}
