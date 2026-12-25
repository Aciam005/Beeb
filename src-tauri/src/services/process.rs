use crate::models::{
    BeebError, ConsoleLevel, ConsoleLine, LaunchTarget, ServerConsoleEvent, ServerEntry,
    ServerLoader, ServerStatus, ServerStatusEvent, TelemetrySnapshot,
};
use crate::services::detector::read_properties_file;
use crate::services::java::{discover_java, probe_java_at, recommended_java_major};
use crate::services::registry::Registry;
use chrono::{Local, Utc};
use regex::Regex;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{broadcast, mpsc, watch, Mutex};
use tokio::task::JoinHandle;

pub const CONSOLE_BUFFER_LIMIT: usize = 2_000;
const CONSOLE_BATCH_WINDOW: Duration = Duration::from_millis(50);
const CONSOLE_BATCH_MAX_LINES: usize = 256;
const LINE_CHANNEL_CAPACITY: usize = 1_024;
const PIPE_DRAIN_GRACE: Duration = Duration::from_millis(250);
const COLLECTOR_SHUTDOWN_GRACE: Duration = Duration::from_secs(1);
const DEFAULT_STOP_TIMEOUT: Duration = Duration::from_secs(30);
const STDIN_WRITE_TIMEOUT: Duration = Duration::from_secs(2);
const KILL_TIMEOUT: Duration = Duration::from_secs(5);
const EXIT_AFTER_KILL_TIMEOUT: Duration = Duration::from_secs(5);
const READ_TAIL_CHUNK: u64 = 64 * 1024;
const READ_TAIL_MAX_BYTES: usize = 4 * 1024 * 1024;
#[cfg(windows)]
const WINDOWS_CREATE_NO_WINDOW: u32 = 0x0800_0000;

const AIKAR_G1GC_FLAGS: &[&str] = &[
    "-XX:+UseG1GC",
    "-XX:+ParallelRefProcEnabled",
    "-XX:MaxGCPauseMillis=200",
    "-XX:+UnlockExperimentalVMOptions",
    "-XX:+DisableExplicitGC",
    "-XX:+AlwaysPreTouch",
    "-XX:G1NewSizePercent=30",
    "-XX:G1MaxNewSizePercent=40",
    "-XX:G1HeapRegionSize=8M",
    "-XX:G1ReservePercent=20",
    "-XX:G1HeapWastePercent=5",
    "-XX:G1MixedGCCountTarget=4",
    "-XX:InitiatingHeapOccupancyPercent=15",
    "-XX:G1MixedGCLiveThresholdPercent=90",
    "-XX:G1RSetUpdatingPauseTimePercent=5",
    "-XX:SurvivorRatio=32",
    "-XX:+PerfDisableSharedMem",
    "-XX:MaxTenuringThreshold=1",
];

#[derive(Debug, Clone)]
pub enum ServerEvent {
    Status(ServerStatusEvent),
    Console(ServerConsoleEvent),
    Telemetry(TelemetrySnapshot),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveServer {
    pub id: String,
    pub name: String,
    pub status: ServerStatus,
}

#[derive(Debug, Clone)]
pub struct LivePlayer {
    pub name: String,
    pub joined_at: Instant,
}

#[derive(Debug, Clone)]
pub(crate) struct TelemetryTarget {
    pub server_id: String,
    pub pid: u32,
    pub status: ServerStatus,
    pub started_at: Instant,
    pub log_players: Vec<String>,
    pub last_overload: Option<Instant>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LaunchPlan {
    program: PathBuf,
    args: Vec<OsString>,
    raw_args: Vec<OsString>,
}

#[derive(Debug, Clone)]
struct JavaSelection {
    path: PathBuf,
    major: u32,
}

enum Ingest {
    Raw(String),
    Line(ConsoleLine),
    Shutdown,
}

struct RunningProcess {
    pid: u32,
    stdin: Option<ChildStdin>,
    started_at: Instant,
    stop_requested: bool,
    ingest: mpsc::Sender<Ingest>,
    exit_tx: watch::Sender<bool>,
    loader: ServerLoader,
}

struct ServerRuntime {
    status: ServerStatus,
    process: Option<RunningProcess>,
    console: VecDeque<ConsoleLine>,
    players: BTreeMap<String, Instant>,
    last_overload: Option<Instant>,
}

impl ServerRuntime {
    fn new() -> Self {
        Self {
            status: ServerStatus::Stopped,
            process: None,
            console: VecDeque::with_capacity(CONSOLE_BUFFER_LIMIT),
            players: BTreeMap::new(),
            last_overload: None,
        }
    }
}

struct Inner {
    registry: Registry,
    state: Mutex<HashMap<String, ServerRuntime>>,
    events: broadcast::Sender<ServerEvent>,
    stop_timeout: Duration,
    shutting_down: AtomicBool,
    active_count: AtomicUsize,
}

#[derive(Clone)]
pub struct ProcessManager {
    inner: Arc<Inner>,
}

impl ProcessManager {
    pub fn new(registry: Registry) -> Self {
        Self::with_stop_timeout(registry, DEFAULT_STOP_TIMEOUT)
    }

    pub(crate) fn with_stop_timeout(registry: Registry, stop_timeout: Duration) -> Self {
        let (events, _) = broadcast::channel(4096);
        Self {
            inner: Arc::new(Inner {
                registry,
                state: Mutex::new(HashMap::new()),
                events,
                stop_timeout,
                shutting_down: AtomicBool::new(false),
                active_count: AtomicUsize::new(0),
            }),
        }
    }

    pub(crate) fn registry(&self) -> &Registry {
        &self.inner.registry
    }

    pub fn subscribe(&self) -> broadcast::Receiver<ServerEvent> {
        self.inner.events.subscribe()
    }

    pub(crate) fn publish(&self, event: ServerEvent) {
        let _ = self.inner.events.send(event);
    }

    pub fn begin_shutdown(&self) {
        self.inner.shutting_down.store(true, Ordering::SeqCst);
    }

    pub fn cancel_shutdown(&self) {
        self.inner.shutting_down.store(false, Ordering::SeqCst);
    }

    pub fn has_active_servers(&self) -> bool {
        self.inner.active_count.load(Ordering::SeqCst) > 0
    }

    pub async fn status(&self, server_id: &str) -> ServerStatus {
        self.inner
            .state
            .lock()
            .await
            .get(server_id)
            .map_or(ServerStatus::Stopped, |runtime| runtime.status)
    }

    pub async fn active_servers(&self) -> Vec<ActiveServer> {
        let active: HashMap<String, ServerStatus> = {
            let state = self.inner.state.lock().await;
            state
                .iter()
                .filter(|(_, runtime)| runtime.status.is_active())
                .map(|(id, runtime)| (id.clone(), runtime.status))
                .collect()
        };
        self.inner
            .registry
            .list_servers()
            .into_iter()
            .filter_map(|entry| {
                active.get(&entry.id).map(|status| ActiveServer {
                    id: entry.id,
                    name: entry.name,
                    status: *status,
                })
            })
            .collect()
    }

    pub(crate) async fn telemetry_targets(&self) -> Vec<TelemetryTarget> {
        let state = self.inner.state.lock().await;
        state
            .iter()
            .filter_map(|(server_id, runtime)| {
                let process = runtime.process.as_ref()?;
                if !runtime.status.is_active() {
                    return None;
                }
                Some(TelemetryTarget {
                    server_id: server_id.clone(),
                    pid: process.pid,
                    status: runtime.status,
                    started_at: process.started_at,
                    log_players: runtime.players.keys().cloned().collect(),
                    last_overload: runtime.last_overload,
                })
            })
            .collect()
    }

    pub async fn live_players(&self, server_id: &str) -> Vec<LivePlayer> {
        let state = self.inner.state.lock().await;
        state.get(server_id).map_or_else(Vec::new, |runtime| {
            runtime
                .players
                .iter()
                .map(|(name, joined_at)| LivePlayer {
                    name: name.clone(),
                    joined_at: *joined_at,
                })
                .collect()
        })
    }

    pub async fn console_tail(&self, server_id: &str, max_lines: usize) -> Vec<ConsoleLine> {
        if max_lines == 0 {
            return Vec::new();
        }
        let state = self.inner.state.lock().await;
        let Some(runtime) = state.get(server_id) else {
            return Vec::new();
        };
        let skip = runtime.console.len().saturating_sub(max_lines);
        runtime.console.iter().skip(skip).cloned().collect()
    }

    pub fn accept_eula(&self, server_id: &str) -> Result<(), BeebError> {
        let entry = self.inner.registry.get_server(server_id)?;
        write_eula_accepted(&entry.root_dir).map_err(|error| BeebError::Io {
            message: format!(
                "Failed to update {}: {error}",
                entry.root_dir.join("eula.txt").display()
            ),
        })
    }

    pub async fn start_server(&self, server_id: &str) -> Result<(), BeebError> {
        if self.inner.shutting_down.load(Ordering::SeqCst) {
            return Err(launch_failed(server_id, "Beeb is shutting down."));
        }
        let entry = self.inner.registry.get_server(server_id)?;
        {
            let state = self.inner.state.lock().await;
            if state
                .get(server_id)
                .is_some_and(|runtime| runtime.process.is_some() && runtime.status.is_active())
            {
                return Err(BeebError::ServerRunning {
                    id: server_id.to_string(),
                });
            }
        }
        if requires_eula(entry.loader) && !is_eula_accepted(&entry.root_dir) {
            return Err(BeebError::EulaNotAccepted {
                server_id: server_id.to_string(),
            });
        }

        let plan_entry = entry.clone();
        let plan = tokio::task::spawn_blocking(move || plan_launch(&plan_entry))
            .await
            .map_err(|error| {
                launch_failed(server_id, format!("Launch planning failed: {error}"))
            })??;

        let mut command = command_for_plan(&plan);
        command
            .current_dir(&entry.root_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut state = self.inner.state.lock().await;
        if self.inner.shutting_down.load(Ordering::SeqCst) {
            return Err(launch_failed(server_id, "Beeb is shutting down."));
        }
        if state
            .get(server_id)
            .is_some_and(|runtime| runtime.process.is_some() && runtime.status.is_active())
        {
            return Err(BeebError::ServerRunning {
                id: server_id.to_string(),
            });
        }

        let mut child = command.spawn().map_err(|error| {
            launch_failed(
                server_id,
                format!("Failed to start {}: {error}", plan.program.display()),
            )
        })?;
        let Some(pid) = child.id() else {
            let _ = child.kill().await;
            return Err(launch_failed(
                server_id,
                "The process did not report a PID.",
            ));
        };
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill().await;
            return Err(launch_failed(server_id, "Failed to open process stdin."));
        };
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill().await;
            return Err(launch_failed(server_id, "Failed to open process stdout."));
        };
        let Some(stderr) = child.stderr.take() else {
            let _ = child.kill().await;
            return Err(launch_failed(server_id, "Failed to open process stderr."));
        };

        let (ingest_tx, ingest_rx) = mpsc::channel(LINE_CHANNEL_CAPACITY);
        let (exit_tx, _) = watch::channel(false);
        let started_at = Instant::now();
        let runtime = state
            .entry(server_id.to_string())
            .or_insert_with(ServerRuntime::new);
        runtime.status = ServerStatus::Starting;
        runtime.console.clear();
        runtime.players.clear();
        runtime.last_overload = None;
        runtime.process = Some(RunningProcess {
            pid,
            stdin: Some(stdin),
            started_at,
            stop_requested: false,
            ingest: ingest_tx.clone(),
            exit_tx: exit_tx.clone(),
            loader: entry.loader,
        });
        self.inner.active_count.fetch_add(1, Ordering::SeqCst);
        drop(state);

        self.publish(ServerEvent::Status(ServerStatusEvent {
            server_id: server_id.to_string(),
            status: ServerStatus::Starting,
        }));

        let stdout_reader = spawn_line_reader(stdout, ingest_tx.clone());
        let stderr_reader = spawn_line_reader(stderr, ingest_tx.clone());
        let collector = tokio::spawn(collect_lines(
            self.clone(),
            server_id.to_string(),
            ingest_rx,
        ));
        tokio::spawn(supervise_process(
            self.clone(),
            server_id.to_string(),
            child,
            ingest_tx,
            collector,
            stdout_reader,
            stderr_reader,
        ));

        if let Err(error) = self.inner.registry.record_started(server_id, Utc::now()) {
            eprintln!("Failed to persist last_started_at for {server_id}: {error}");
        }
        Ok(())
    }

    pub async fn send_command(&self, server_id: &str, command: &str) -> Result<(), BeebError> {
        let command = command.trim();
        if command.is_empty() {
            return Err(BeebError::InvalidInput {
                message: "Command cannot be empty.".to_string(),
            });
        }
        if command.contains(['\r', '\n']) {
            return Err(BeebError::InvalidInput {
                message: "Command cannot contain line breaks.".to_string(),
            });
        }

        let ingest_tx = {
            let mut state = self.inner.state.lock().await;
            let Some(runtime) = state.get_mut(server_id) else {
                return Err(BeebError::ServerNotRunning {
                    id: server_id.to_string(),
                });
            };
            let Some(process) = runtime.process.as_mut() else {
                return Err(BeebError::ServerNotRunning {
                    id: server_id.to_string(),
                });
            };
            if runtime.status == ServerStatus::Stopping {
                return Err(process_control_failed(server_id, "Server is stopping."));
            }
            let Some(stdin) = process.stdin.as_mut() else {
                return Err(process_control_failed(server_id, "Server stdin is closed."));
            };
            write_stdin_line(stdin, command).await.map_err(|error| {
                process_control_failed(server_id, format!("Failed to write command: {error}"))
            })?;
            process.ingest.clone()
        };

        let echo = ConsoleLine {
            timestamp: Some(Local::now().format("%H:%M:%S").to_string()),
            level: ConsoleLevel::Cmd,
            message: format!("> {command}"),
        };
        let _ = ingest_tx.send(Ingest::Line(echo)).await;
        Ok(())
    }

    pub async fn stop_server(&self, server_id: &str) -> Result<(), BeebError> {
        let (status_changed, mut exit_rx) = {
            let mut state = self.inner.state.lock().await;
            let Some(runtime) = state.get_mut(server_id) else {
                return Err(BeebError::ServerNotRunning {
                    id: server_id.to_string(),
                });
            };
            let Some(process) = runtime.process.as_mut() else {
                return Err(BeebError::ServerNotRunning {
                    id: server_id.to_string(),
                });
            };
            let exit_rx = process.exit_tx.subscribe();
            if runtime.status == ServerStatus::Stopping {
                (false, exit_rx)
            } else {
                let command = stop_command(process.loader);
                let Some(stdin) = process.stdin.as_mut() else {
                    return Err(process_control_failed(server_id, "Server stdin is closed."));
                };
                write_stdin_line(stdin, command).await.map_err(|error| {
                    process_control_failed(
                        server_id,
                        format!("Failed to send stop command: {error}"),
                    )
                })?;
                process.stop_requested = true;
                runtime.status = ServerStatus::Stopping;
                (true, exit_rx)
            }
        };

        if status_changed {
            self.publish(ServerEvent::Status(ServerStatusEvent {
                server_id: server_id.to_string(),
                status: ServerStatus::Stopping,
            }));
        }

        if wait_for_exit(&mut exit_rx, self.inner.stop_timeout).await {
            return Ok(());
        }

        match self.kill_server(server_id).await {
            Ok(()) | Err(BeebError::ServerNotRunning { .. }) => Ok(()),
            Err(error) => Err(error),
        }
    }

    pub async fn kill_server(&self, server_id: &str) -> Result<(), BeebError> {
        let (pid, mut exit_rx) = {
            let mut state = self.inner.state.lock().await;
            let Some(runtime) = state.get_mut(server_id) else {
                return Err(BeebError::ServerNotRunning {
                    id: server_id.to_string(),
                });
            };
            let Some(process) = runtime.process.as_mut() else {
                return Err(BeebError::ServerNotRunning {
                    id: server_id.to_string(),
                });
            };
            process.stop_requested = true;
            (process.pid, process.exit_tx.subscribe())
        };

        let kill_result = tokio::time::timeout(KILL_TIMEOUT, kill_process_tree(pid)).await;
        if wait_for_exit(&mut exit_rx, EXIT_AFTER_KILL_TIMEOUT).await {
            return Ok(());
        }

        let reason = match kill_result {
            Ok(Ok(())) => "process did not exit after termination".to_string(),
            Ok(Err(error)) => format!("failed to terminate process tree: {error}"),
            Err(_) => "timed out while terminating process tree".to_string(),
        };
        Err(process_control_failed(server_id, reason))
    }

    pub async fn restart_server(&self, server_id: &str) -> Result<(), BeebError> {
        let running = {
            let state = self.inner.state.lock().await;
            state
                .get(server_id)
                .is_some_and(|runtime| runtime.process.is_some() && runtime.status.is_active())
        };
        if running {
            self.stop_server(server_id).await?;
        }
        self.start_server(server_id).await
    }

    pub async fn graceful_stop_all(&self) -> Result<(), BeebError> {
        let active_ids: Vec<String> = {
            let state = self.inner.state.lock().await;
            state
                .iter()
                .filter(|(_, runtime)| runtime.process.is_some() && runtime.status.is_active())
                .map(|(id, _)| id.clone())
                .collect()
        };

        let mut tasks = tokio::task::JoinSet::new();
        for id in active_ids {
            let manager = self.clone();
            tasks.spawn(async move {
                match manager.stop_server(&id).await {
                    Ok(()) | Err(BeebError::ServerNotRunning { .. }) => Ok(()),
                    Err(error) => Err(error),
                }
            });
        }

        let mut first_error = None;
        while let Some(result) = tasks.join_next().await {
            let error = match result {
                Ok(Ok(())) => None,
                Ok(Err(error)) => Some(error),
                Err(error) => Some(process_control_failed(
                    "unknown",
                    format!("Stop task failed: {error}"),
                )),
            };
            if first_error.is_none() {
                first_error = error;
            }
        }
        if let Some(error) = first_error {
            return Err(error);
        }
        if self.has_active_servers() {
            return Err(process_control_failed(
                "unknown",
                "One or more servers are still running.",
            ));
        }
        Ok(())
    }

    pub fn read_latest_log(
        &self,
        server_id: &str,
        max_lines: usize,
    ) -> Result<Vec<ConsoleLine>, BeebError> {
        let entry = self.inner.registry.get_server(server_id)?;
        if max_lines == 0 {
            return Ok(Vec::new());
        }
        let max_lines = max_lines.min(CONSOLE_BUFFER_LIMIT);
        let path = entry.root_dir.join("logs").join("latest.log");
        match read_tail_lines(&path, max_lines) {
            Ok(lines) => Ok(lines.iter().map(|line| parse_console_line(line)).collect()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(BeebError::Io {
                message: format!("Failed to read {}: {error}", path.display()),
            }),
        }
    }
}

fn launch_failed(server_id: &str, message: impl Into<String>) -> BeebError {
    BeebError::LaunchFailed {
        server_id: server_id.to_string(),
        message: message.into(),
    }
}

fn process_control_failed(server_id: &str, message: impl Into<String>) -> BeebError {
    BeebError::ProcessControlFailed {
        server_id: server_id.to_string(),
        message: message.into(),
    }
}

fn requires_eula(loader: ServerLoader) -> bool {
    !matches!(loader, ServerLoader::Velocity | ServerLoader::BungeeCord)
}

fn is_eula_accepted(root_dir: &Path) -> bool {
    let properties = read_properties_file(&root_dir.join("eula.txt"));
    properties
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("eula"))
        .is_some_and(|(_, value)| value.trim().eq_ignore_ascii_case("true"))
}

fn write_eula_accepted(root_dir: &Path) -> io::Result<()> {
    let path = root_dir.join("eula.txt");
    let content = match fs::read(&path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };

    if content.is_empty() {
        return fs::write(
            &path,
            "#By changing the setting below to TRUE you are indicating your agreement to our EULA (https://aka.ms/MinecraftEULA).\neula=true\n",
        );
    }

    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut output = String::with_capacity(content.len() + 16);
    let mut replaced = false;
    for segment in content.split_inclusive('\n') {
        let (line, ending) = if let Some(line) = segment.strip_suffix("\r\n") {
            (line, "\r\n")
        } else if let Some(line) = segment.strip_suffix('\n') {
            (line, "\n")
        } else {
            (segment, "")
        };
        let mut parts = line.splitn(2, '=');
        let key = parts.next().unwrap_or_default().trim();
        let is_eula = !key.starts_with('#') && key.eq_ignore_ascii_case("eula");
        if is_eula {
            output.push_str("eula=true");
            output.push_str(ending);
            replaced = true;
        } else {
            output.push_str(segment);
        }
    }
    if !replaced {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push_str(newline);
        }
        output.push_str("eula=true");
        output.push_str(newline);
    }
    fs::write(&path, output)
}

fn stop_command(loader: ServerLoader) -> &'static str {
    if matches!(loader, ServerLoader::Velocity | ServerLoader::BungeeCord) {
        "end"
    } else {
        "stop"
    }
}

fn plan_launch(entry: &ServerEntry) -> Result<LaunchPlan, BeebError> {
    if let LaunchTarget::CustomScript { script_path } = &entry.launch_target {
        return plan_custom_script(entry, script_path);
    }
    let java = resolve_java(entry)?;
    plan_java_launch(entry, &java.path, java.major)
}

fn resolve_java(entry: &ServerEntry) -> Result<JavaSelection, BeebError> {
    if let Some(path) = &entry.java_path_override {
        let installation = probe_java_at(path).ok_or_else(|| {
            launch_failed(
                &entry.id,
                format!(
                    "Java override is not a usable Java executable: {}",
                    path.display()
                ),
            )
        })?;
        return Ok(JavaSelection {
            path: installation.path,
            major: installation.major,
        });
    }

    let installations = discover_java();
    if installations.is_empty() {
        return Err(launch_failed(
            &entry.id,
            "No Java runtime was found. Install Java or choose a Java executable in Server Settings.",
        ));
    }
    let recommended = entry.mc_version.as_deref().and_then(recommended_java_major);
    let selected = recommended
        .and_then(|major| {
            installations
                .iter()
                .find(|installation| installation.major == major)
        })
        .unwrap_or(&installations[0]);
    Ok(JavaSelection {
        path: selected.path.clone(),
        major: selected.major,
    })
}

fn plan_java_launch(
    entry: &ServerEntry,
    java_path: &Path,
    java_major: u32,
) -> Result<LaunchPlan, BeebError> {
    let mut args = Vec::new();
    let memory = entry.memory_gb.max(1);
    match entry.gc_preset {
        crate::models::GcPreset::AikarG1GC => {
            args.push(format!("-Xms{memory}G").into());
            args.push(format!("-Xmx{memory}G").into());
            args.extend(AIKAR_G1GC_FLAGS.iter().map(OsString::from));
        }
        crate::models::GcPreset::GenerationalZGC => {
            if java_major < 21 {
                return Err(launch_failed(
                    &entry.id,
                    format!(
                        "Generational ZGC requires Java 21 or newer, but Java {java_major} is selected."
                    ),
                ));
            }
            args.push(format!("-Xms{memory}G").into());
            args.push(format!("-Xmx{memory}G").into());
            args.push("-XX:+UseZGC".into());
            if java_major <= 23 {
                args.push("-XX:+ZGenerational".into());
            }
        }
        crate::models::GcPreset::DefaultJvm => {
            args.push(format!("-Xmx{memory}G").into());
        }
    }

    match &entry.launch_target {
        LaunchTarget::Jar { jar_path } => {
            if !jar_path.is_file() {
                return Err(launch_failed(
                    &entry.id,
                    format!("Server JAR not found: {}", jar_path.display()),
                ));
            }
            let user_args = read_user_jvm_args(&entry.root_dir)?;
            args.extend(user_args.into_iter().map(OsString::from));
            args.extend(custom_jvm_flags(entry));
            args.push("-jar".into());
            args.push(jar_path.as_os_str().to_os_string());
            args.push("nogui".into());
        }
        LaunchTarget::ForgeArgsFile { args_file } => {
            if !args_file.is_file() {
                return Err(launch_failed(
                    &entry.id,
                    format!(
                        "Forge/NeoForge args file not found: {}",
                        args_file.display()
                    ),
                ));
            }
            let user_args = read_user_jvm_args(&entry.root_dir)?;
            args.extend(user_args.into_iter().map(OsString::from));
            args.extend(custom_jvm_flags(entry));
            let mut argfile = OsString::from("@");
            argfile.push(args_file.as_os_str());
            args.push(argfile);
            args.push("nogui".into());
        }
        LaunchTarget::CustomScript { .. } => unreachable!("custom scripts do not use Java"),
    }

    Ok(LaunchPlan {
        program: java_path.to_path_buf(),
        args,
        raw_args: Vec::new(),
    })
}

fn custom_jvm_flags(entry: &ServerEntry) -> impl Iterator<Item = OsString> + '_ {
    entry
        .custom_jvm_flags
        .iter()
        .filter(|flag| !flag.trim().is_empty())
        .cloned()
        .map(OsString::from)
}

fn read_user_jvm_args(root_dir: &Path) -> Result<Vec<String>, BeebError> {
    let path = root_dir.join("user_jvm_args.txt");
    let text = match fs::read(&path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(BeebError::Io {
                message: format!("Failed to read {}: {error}", path.display()),
            })
        }
    };
    Ok(tokenize_argfile(&text)
        .into_iter()
        .filter(|token| !is_managed_jvm_flag(token))
        .collect())
}

fn tokenize_argfile(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for line in text.lines() {
        let mut current = String::new();
        let mut in_token = false;
        let mut quote: Option<char> = None;
        let mut escaped = false;
        for ch in line.chars() {
            if let Some(active_quote) = quote {
                if escaped {
                    if ch != active_quote && ch != '\\' {
                        current.push('\\');
                    }
                    current.push(ch);
                    escaped = false;
                } else if ch == '\\' && active_quote == '"' {
                    escaped = true;
                } else if ch == active_quote {
                    quote = None;
                } else {
                    current.push(ch);
                }
            } else if ch == '#' {
                break;
            } else if ch == '"' || ch == '\'' {
                quote = Some(ch);
                in_token = true;
            } else if ch.is_whitespace() {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            } else {
                current.push(ch);
                in_token = true;
            }
        }
        if escaped {
            current.push('\\');
        }
        if in_token {
            tokens.push(current);
        }
    }
    tokens
}

fn is_managed_jvm_flag(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    if lower.starts_with("-xmx") || lower.starts_with("-xms") {
        return true;
    }
    if lower == "-xx:+zgenerational" || lower == "-xx:-zgenerational" {
        return true;
    }
    ["-xx:+use", "-xx:-use"]
        .iter()
        .any(|prefix| lower.starts_with(prefix) && lower.ends_with("gc"))
}

fn plan_custom_script(entry: &ServerEntry, script_path: &Path) -> Result<LaunchPlan, BeebError> {
    if !script_path.is_file() {
        return Err(launch_failed(
            &entry.id,
            format!("Startup script not found: {}", script_path.display()),
        ));
    }
    let extension = script_path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    #[cfg(windows)]
    {
        if extension == "bat" || extension == "cmd" {
            let mut raw = OsString::from("\"\"");
            raw.push(script_path.as_os_str());
            raw.push("\"\"");
            return Ok(LaunchPlan {
                program: PathBuf::from("cmd.exe"),
                args: vec!["/D".into(), "/S".into(), "/C".into()],
                raw_args: vec![raw],
            });
        }
        Ok(LaunchPlan {
            program: PathBuf::from("sh"),
            args: vec![script_path.as_os_str().to_os_string()],
            raw_args: Vec::new(),
        })
    }

    #[cfg(not(windows))]
    {
        let _ = extension;
        Ok(LaunchPlan {
            program: PathBuf::from("sh"),
            args: vec![script_path.as_os_str().to_os_string()],
            raw_args: Vec::new(),
        })
    }
}

fn command_for_plan(plan: &LaunchPlan) -> Command {
    let mut command = Command::new(&plan.program);
    command.args(&plan.args);
    #[cfg(windows)]
    {
        for raw in &plan.raw_args {
            command.raw_arg(raw);
        }
        command.creation_flags(WINDOWS_CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        debug_assert!(plan.raw_args.is_empty());
    }
    #[cfg(unix)]
    {
        command.process_group(0);
    }
    command
}

async fn write_stdin_line(stdin: &mut ChildStdin, line: &str) -> io::Result<()> {
    let write = async {
        stdin.write_all(line.as_bytes()).await?;
        stdin.write_all(b"\n").await?;
        stdin.flush().await
    };
    match tokio::time::timeout(STDIN_WRITE_TIMEOUT, write).await {
        Ok(result) => result,
        Err(_) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "timed out writing to server stdin",
        )),
    }
}

fn spawn_line_reader<R>(reader: R, tx: mpsc::Sender<Ingest>) -> JoinHandle<()>
where
    R: AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut reader = BufReader::new(reader);
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    while matches!(buffer.last(), Some(b'\n' | b'\r')) {
                        buffer.pop();
                    }
                    let line = String::from_utf8_lossy(&buffer).into_owned();
                    if tx.send(Ingest::Raw(line)).await.is_err() {
                        break;
                    }
                }
            }
        }
    })
}

async fn collect_lines(manager: ProcessManager, server_id: String, mut rx: mpsc::Receiver<Ingest>) {
    let mut pending = Vec::new();
    let mut ticker = tokio::time::interval(CONSOLE_BATCH_WINDOW);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    ticker.tick().await;

    loop {
        tokio::select! {
            message = rx.recv() => {
                match message {
                    Some(Ingest::Raw(raw)) => {
                        let line = parse_console_line(&raw);
                        apply_line_effects(&manager, &server_id, &line).await;
                        pending.push(line);
                        if pending.len() >= CONSOLE_BATCH_MAX_LINES {
                            flush_console(&manager, &server_id, &mut pending).await;
                        }
                    }
                    Some(Ingest::Line(line)) => {
                        pending.push(line);
                        if pending.len() >= CONSOLE_BATCH_MAX_LINES {
                            flush_console(&manager, &server_id, &mut pending).await;
                        }
                    }
                    Some(Ingest::Shutdown) | None => {
                        flush_console(&manager, &server_id, &mut pending).await;
                        break;
                    }
                }
            }
            _ = ticker.tick() => {
                if !pending.is_empty() {
                    flush_console(&manager, &server_id, &mut pending).await;
                }
            }
        }
    }
}

async fn flush_console(manager: &ProcessManager, server_id: &str, pending: &mut Vec<ConsoleLine>) {
    if pending.is_empty() {
        return;
    }
    let lines = std::mem::take(pending);
    let stored = {
        let mut state = manager.inner.state.lock().await;
        if let Some(runtime) = state.get_mut(server_id) {
            for line in &lines {
                push_console_line(runtime, line.clone());
            }
            true
        } else {
            false
        }
    };
    if stored {
        manager.publish(ServerEvent::Console(ServerConsoleEvent {
            server_id: server_id.to_string(),
            lines,
        }));
    }
}

fn push_console_line(runtime: &mut ServerRuntime, line: ConsoleLine) {
    if runtime.console.len() == CONSOLE_BUFFER_LIMIT {
        runtime.console.pop_front();
    }
    runtime.console.push_back(line);
}

async fn apply_line_effects(manager: &ProcessManager, server_id: &str, line: &ConsoleLine) {
    let message = line.message.trim();
    let joined = player_join_name(message);
    let left = player_leave_name(message);
    let overloaded = message.contains("Can't keep up!");

    let online_transition = {
        let mut state = manager.inner.state.lock().await;
        let Some(runtime) = state.get_mut(server_id) else {
            return;
        };
        let Some(process) = runtime.process.as_ref() else {
            return;
        };
        if overloaded {
            runtime.last_overload = Some(Instant::now());
        }
        if let Some(name) = joined {
            runtime.players.insert(name, Instant::now());
        }
        if let Some(name) = left {
            runtime.players.remove(&name);
        }
        if runtime.status == ServerStatus::Starting && readiness_message(message, process.loader) {
            runtime.status = ServerStatus::Online;
            true
        } else {
            false
        }
    };

    if online_transition {
        manager.publish(ServerEvent::Status(ServerStatusEvent {
            server_id: server_id.to_string(),
            status: ServerStatus::Online,
        }));
    }
}

async fn supervise_process(
    manager: ProcessManager,
    server_id: String,
    mut child: Child,
    ingest_tx: mpsc::Sender<Ingest>,
    collector: JoinHandle<()>,
    mut stdout_reader: JoinHandle<()>,
    mut stderr_reader: JoinHandle<()>,
) {
    let wait_result = child.wait().await;
    let success = wait_result.as_ref().is_ok_and(|status| status.success());

    let readers_done = tokio::time::timeout(PIPE_DRAIN_GRACE, async {
        let _ = (&mut stdout_reader).await;
        let _ = (&mut stderr_reader).await;
    })
    .await
    .is_ok();
    if !readers_done {
        stdout_reader.abort();
        stderr_reader.abort();
    }

    let _ = tokio::time::timeout(COLLECTOR_SHUTDOWN_GRACE, ingest_tx.send(Ingest::Shutdown)).await;
    let mut collector = collector;
    if tokio::time::timeout(COLLECTOR_SHUTDOWN_GRACE, &mut collector)
        .await
        .is_err()
    {
        collector.abort();
    }

    let exit = {
        let mut state = manager.inner.state.lock().await;
        let Some(runtime) = state.get_mut(&server_id) else {
            return;
        };
        let Some(process) = runtime.process.take() else {
            return;
        };
        let status = if process.stop_requested || success {
            ServerStatus::Stopped
        } else {
            ServerStatus::Crashed
        };
        let was_active = runtime.status.is_active();
        runtime.status = status;
        if was_active {
            manager.inner.active_count.fetch_sub(1, Ordering::SeqCst);
        }
        (status, process.exit_tx)
    };
    let (status, exit_tx) = exit;

    if let Err(error) = manager
        .inner
        .registry
        .record_stopped(&server_id, Utc::now())
    {
        eprintln!("Failed to persist last_stopped_at for {server_id}: {error}");
    }
    manager.publish(ServerEvent::Status(ServerStatusEvent { server_id, status }));
    let _ = exit_tx.send(true);
}

async fn wait_for_exit(rx: &mut watch::Receiver<bool>, timeout: Duration) -> bool {
    if *rx.borrow() {
        return true;
    }
    matches!(
        tokio::time::timeout(timeout, rx.wait_for(|exited| *exited)).await,
        Ok(Ok(_))
    )
}

async fn kill_process_tree(pid: u32) -> io::Result<()> {
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let taskkill = root.join("System32").join("taskkill.exe");
        let status = Command::new(taskkill)
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(WINDOWS_CREATE_NO_WINDOW)
            .status()
            .await?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!("taskkill exited with {status}")))
        }
    }
    #[cfg(unix)]
    {
        let result = unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
        if result == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ESRCH) {
            Ok(())
        } else {
            Err(error)
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = pid;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Force termination is not supported on this platform",
        ))
    }
}

fn read_tail_lines(path: &Path, max_lines: usize) -> io::Result<Vec<String>> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let mut position = length;
    let mut buffer = Vec::new();
    let mut newline_count = 0usize;

    while position > 0 && newline_count <= max_lines && buffer.len() < READ_TAIL_MAX_BYTES {
        let read_size = READ_TAIL_CHUNK.min(position);
        position -= read_size;
        file.seek(SeekFrom::Start(position))?;
        let mut chunk = vec![0; read_size as usize];
        file.read_exact(&mut chunk)?;
        newline_count += chunk.iter().filter(|&&byte| byte == b'\n').count();
        chunk.extend_from_slice(&buffer);
        buffer = chunk;
    }

    let text = String::from_utf8_lossy(&buffer);
    let mut lines: Vec<&str> = text.lines().collect();
    if lines.len() > max_lines {
        lines = lines.split_off(lines.len() - max_lines);
    }
    Ok(lines.into_iter().map(str::to_string).collect())
}

fn player_join_name(message: &str) -> Option<String> {
    static JOIN_RE: OnceLock<Regex> = OnceLock::new();
    let regex = JOIN_RE.get_or_init(|| {
        Regex::new(r"^([A-Za-z0-9_.-]{1,32}) joined the game$").expect("valid join regex")
    });
    regex
        .captures(message)
        .and_then(|captures| captures.get(1))
        .map(|name| name.as_str().to_string())
}

fn player_leave_name(message: &str) -> Option<String> {
    static LEAVE_RE: OnceLock<Regex> = OnceLock::new();
    let regex = LEAVE_RE.get_or_init(|| {
        Regex::new(r"^([A-Za-z0-9_.-]{1,32}) left the game$").expect("valid leave regex")
    });
    regex
        .captures(message)
        .and_then(|captures| captures.get(1))
        .map(|name| name.as_str().to_string())
}

fn readiness_message(message: &str, loader: ServerLoader) -> bool {
    static DONE_RE: OnceLock<Regex> = OnceLock::new();
    let done =
        DONE_RE.get_or_init(|| Regex::new(r"Done \(\d+(?:\.\d+)?s\)!").expect("valid done regex"));
    if done.is_match(message) {
        return true;
    }
    matches!(loader, ServerLoader::Velocity | ServerLoader::BungeeCord)
        && message.contains("Listening on")
}

fn parse_console_line(raw: &str) -> ConsoleLine {
    let raw = raw.trim_end_matches(['\r', '\n']);
    if let Some(captures) = same_bracket_prefix_regex().captures(raw) {
        return ConsoleLine {
            timestamp: Some(captures[1].to_string()),
            level: parse_level_token(&captures[2]).unwrap_or(ConsoleLevel::Info),
            message: clean_message(&captures[3]),
        };
    }
    if let Some(captures) = bracket_timestamp_regex().captures(raw) {
        let timestamp = captures[1].to_string();
        let rest = captures[2].trim_start();
        if let Some((level, message)) = parse_level_bracket(rest) {
            return ConsoleLine {
                timestamp: Some(timestamp),
                level,
                message,
            };
        }
        return ConsoleLine {
            timestamp: Some(timestamp),
            level: ConsoleLevel::Info,
            message: clean_message(rest),
        };
    }
    if let Some((level, message)) = parse_level_bracket(raw) {
        return ConsoleLine {
            timestamp: None,
            level,
            message,
        };
    }
    ConsoleLine {
        timestamp: None,
        level: ConsoleLevel::Info,
        message: raw.to_string(),
    }
}

fn same_bracket_prefix_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r"^\[(\d{2}:\d{2}:\d{2})\s+([A-Za-z]+)\]:?\s*(.*)$")
            .expect("valid same-bracket prefix regex")
    })
}

fn bracket_timestamp_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r"^\[(\d{2}:\d{2}:\d{2})\]\s*(.*)$").expect("valid bracket timestamp regex")
    })
}

fn parse_level_bracket(text: &str) -> Option<(ConsoleLevel, String)> {
    let rest = text.strip_prefix('[')?;
    let end = rest.find(']')?;
    let inner = &rest[..end];
    let level = inner
        .rsplit_once('/')
        .and_then(|(_, token)| parse_level_token(token.trim()))
        .or_else(|| parse_level_token(inner.trim()))?;

    let mut cursor = rest[end + 1..].trim_start();
    if let Some(after_open) = cursor.strip_prefix('[') {
        if let Some(close) = after_open.find(']') {
            let after_bracket = after_open[close + 1..].trim_start();
            if let Some(after_colon) = after_bracket.strip_prefix(':') {
                cursor = after_colon.trim_start();
            }
        }
    }
    if let Some(after_colon) = cursor.strip_prefix(':') {
        cursor = after_colon.trim_start();
    }
    Some((level, cursor.trim_end().to_string()))
}

fn parse_level_token(token: &str) -> Option<ConsoleLevel> {
    match token.trim().to_ascii_uppercase().as_str() {
        "INFO" | "DEBUG" | "TRACE" => Some(ConsoleLevel::Info),
        "WARN" | "WARNING" => Some(ConsoleLevel::Warn),
        "ERROR" | "FATAL" | "SEVERE" => Some(ConsoleLevel::Error),
        _ => None,
    }
}

fn clean_message(message: &str) -> String {
    message.trim_start().trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::GcPreset;
    use crate::services::telemetry::{telemetry_tick, SysinfoSampler};
    use crate::services::TempDir;
    use std::sync::Mutex as StdMutex;

    const WAIT: Duration = Duration::from_secs(5);

    fn fake_script_body() -> &'static str {
        if cfg!(windows) {
            "@echo off\r\n\
echo [12:00:00] [Server thread/INFO]: Starting fake server\r\n\
echo [12:00:01] [Server thread/INFO]: Done (0.123s)! For help, type \"help\"\r\n\
:loop\r\n\
set \"line=\"\r\n\
set /p \"line=\"\r\n\
if not defined line goto loop\r\n\
if /I \"%line%\"==\"crash\" exit /b 7\r\n\
if /I \"%line%\"==\"stop\" goto stopped\r\n\
if /I \"%line%\"==\"overload\" echo [12:00:02] [Server thread/WARN]: Can't keep up! Is the server overloaded?\r\n\
if /I \"%line%\"==\"join\" echo [12:00:03] [Server thread/INFO]: Alex joined the game\r\n\
if /I \"%line%\"==\"leave\" echo [12:00:04] [Server thread/INFO]: Alex left the game\r\n\
echo [12:00:05] [Server thread/INFO]: echo %line%\r\n\
goto loop\r\n\
:stopped\r\n\
echo [12:00:06] [Server thread/INFO]: Stopping server\r\n\
exit /b 0\r\n"
        } else {
            "#!/bin/sh\n\
echo '[12:00:00] [Server thread/INFO]: Starting fake server'\n\
echo '[12:00:01] [Server thread/INFO]: Done (0.123s)! For help, type \"help\"'\n\
while IFS= read -r line; do\n\
  case \"$line\" in\n\
    crash) exit 7 ;;\n\
    stop) echo '[12:00:06] [Server thread/INFO]: Stopping server'; exit 0 ;;\n\
    overload) echo \"[12:00:02] [Server thread/WARN]: Can't keep up! Is the server overloaded?\" ;;\n\
    join) echo '[12:00:03] [Server thread/INFO]: Alex joined the game' ;;\n\
    leave) echo '[12:00:04] [Server thread/INFO]: Alex left the game' ;;\n\
    *) echo \"[12:00:05] [Server thread/INFO]: echo $line\" ;;\n\
  esac\n\
done\n"
        }
    }

    fn ignoring_stop_script_body() -> &'static str {
        if cfg!(windows) {
            "@echo off\r\n\
echo [12:00:01] [Server thread/INFO]: Done (0.123s)! For help, type \"help\"\r\n\
:loop\r\n\
set \"line=\"\r\n\
set /p \"line=\"\r\n\
goto loop\r\n"
        } else {
            "#!/bin/sh\n\
echo '[12:00:01] [Server thread/INFO]: Done (0.123s)! For help, type \"help\"'\n\
while IFS= read -r line; do :; done\n"
        }
    }

    fn write_script(root: &Path, name: &str, body: &str) -> PathBuf {
        let file_name = if cfg!(windows) {
            format!("{name}.bat")
        } else {
            format!("{name}.sh")
        };
        let path = root.join(file_name);
        fs::write(&path, body).unwrap();
        path
    }

    fn add_custom_server(registry: &Registry, root: &Path, name: &str, body: &str) -> ServerEntry {
        fs::create_dir_all(root).unwrap();
        fs::write(root.join("eula.txt"), "eula=true\n").unwrap();
        let script_path = write_script(root, "run server", body);
        let entry = ServerEntry::new(
            name,
            root,
            LaunchTarget::CustomScript { script_path },
            ServerLoader::Custom,
            None,
        );
        registry.add_server(entry).unwrap()
    }

    fn new_manager(temp: &TempDir) -> (Registry, ProcessManager) {
        let registry = Registry::load(temp.path().join("config")).unwrap();
        let manager = ProcessManager::new(registry.clone());
        (registry, manager)
    }

    async fn wait_for_status(
        manager: &ProcessManager,
        id: &str,
        expected: ServerStatus,
        timeout: Duration,
    ) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            if manager.status(id).await == expected {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn wait_for_console(
        manager: &ProcessManager,
        id: &str,
        expected: &str,
        timeout: Duration,
    ) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let lines = manager.console_tail(id, CONSOLE_BUFFER_LIMIT).await;
            if lines.iter().any(|line| line.message.contains(expected)) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn wait_for_players(
        manager: &ProcessManager,
        id: &str,
        expected: &[&str],
        timeout: Duration,
    ) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            let players = manager
                .telemetry_targets()
                .await
                .into_iter()
                .find(|target| target.server_id == id)
                .map(|target| target.log_players)
                .unwrap_or_default();
            if players.len() == expected.len()
                && expected
                    .iter()
                    .all(|name| players.iter().any(|p| p == name))
            {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    async fn assert_status_event(
        events: &mut broadcast::Receiver<ServerEvent>,
        expected: ServerStatus,
    ) {
        let deadline = Instant::now() + WAIT;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let event = tokio::time::timeout(remaining, events.recv())
                .await
                .expect("timed out waiting for status event")
                .expect("event bus closed");
            if let ServerEvent::Status(event) = event {
                if event.status == expected {
                    return;
                }
            }
        }
    }

    async fn assert_telemetry_event(
        events: &mut broadcast::Receiver<ServerEvent>,
    ) -> TelemetrySnapshot {
        let deadline = Instant::now() + WAIT;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let event = tokio::time::timeout(remaining, events.recv())
                .await
                .expect("timed out waiting for telemetry event")
                .expect("event bus closed");
            if let ServerEvent::Telemetry(snapshot) = event {
                return snapshot;
            }
        }
    }

    #[test]
    fn eula_write_preserves_other_lines_and_handles_missing_file() {
        let temp = TempDir::new();
        let root = temp.path().join("server");
        fs::create_dir_all(&root).unwrap();

        assert!(!is_eula_accepted(&root));
        write_eula_accepted(&root).unwrap();
        assert!(is_eula_accepted(&root));
        let created = fs::read_to_string(root.join("eula.txt")).unwrap();
        assert!(created.contains("eula=true"));

        fs::write(
            root.join("eula.txt"),
            "# keep this\r\neula = false\r\nmotd=hello\r\n",
        )
        .unwrap();
        assert!(!is_eula_accepted(&root));
        write_eula_accepted(&root).unwrap();
        assert!(is_eula_accepted(&root));
        let updated = fs::read_to_string(root.join("eula.txt")).unwrap();
        assert_eq!(updated, "# keep this\r\neula=true\r\nmotd=hello\r\n");

        fs::write(root.join("eula.txt"), "motd=hello\n").unwrap();
        write_eula_accepted(&root).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("eula.txt")).unwrap(),
            "motd=hello\neula=true\n"
        );

        fs::write(root.join("eula.txt"), "eula = TRUE").unwrap();
        assert!(is_eula_accepted(&root));
    }

    #[test]
    fn proxies_do_not_require_eula() {
        assert!(!requires_eula(ServerLoader::Velocity));
        assert!(!requires_eula(ServerLoader::BungeeCord));
        assert!(requires_eula(ServerLoader::Vanilla));
        assert!(requires_eula(ServerLoader::Paper));
        assert!(requires_eula(ServerLoader::Custom));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn missing_eula_blocks_start_and_accept_allows_it() {
        let temp = TempDir::new();
        let (registry, manager) = new_manager(&temp);
        let root = temp.path().join("eula server");
        let entry = add_custom_server(&registry, &root, "EULA Server", fake_script_body());
        fs::remove_file(root.join("eula.txt")).unwrap();

        assert!(matches!(
            manager.start_server(&entry.id).await,
            Err(BeebError::EulaNotAccepted { .. })
        ));
        assert_eq!(manager.status(&entry.id).await, ServerStatus::Stopped);
        manager.accept_eula(&entry.id).unwrap();
        manager.start_server(&entry.id).await.unwrap();
        assert!(wait_for_status(&manager, &entry.id, ServerStatus::Online, WAIT).await);
        manager.stop_server(&entry.id).await.unwrap();
        assert_eq!(manager.status(&entry.id).await, ServerStatus::Stopped);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn custom_script_lifecycle_streams_console_commands_players_and_overload() {
        let temp = TempDir::new();
        let (registry, manager) = new_manager(&temp);
        let root = temp.path().join("My Server With Spaces");
        let entry = add_custom_server(&registry, &root, "Fake Server", fake_script_body());
        let mut events = manager.subscribe();

        manager.start_server(&entry.id).await.unwrap();
        assert!(wait_for_status(&manager, &entry.id, ServerStatus::Online, WAIT).await);
        assert_status_event(&mut events, ServerStatus::Starting).await;
        assert_status_event(&mut events, ServerStatus::Online).await;
        assert!(wait_for_console(&manager, &entry.id, "Done (0.123s)!", WAIT).await);

        let lines = manager.console_tail(&entry.id, CONSOLE_BUFFER_LIMIT).await;
        let done = lines
            .iter()
            .find(|line| line.message.contains("Done (0.123s)!"))
            .unwrap();
        assert_eq!(done.timestamp.as_deref(), Some("12:00:01"));
        assert_eq!(done.level, ConsoleLevel::Info);

        manager.send_command(&entry.id, "say hello").await.unwrap();
        assert!(wait_for_console(&manager, &entry.id, "> say hello", WAIT).await);
        assert!(wait_for_console(&manager, &entry.id, "echo say hello", WAIT).await);
        let lines = manager.console_tail(&entry.id, CONSOLE_BUFFER_LIMIT).await;
        assert!(lines
            .iter()
            .any(|line| line.level == ConsoleLevel::Cmd && line.message == "> say hello"));

        assert!(matches!(
            manager.send_command(&entry.id, "say\nop Steve").await,
            Err(BeebError::InvalidInput { .. })
        ));
        assert!(matches!(
            manager.send_command(&entry.id, "   ").await,
            Err(BeebError::InvalidInput { .. })
        ));

        manager.send_command(&entry.id, "join").await.unwrap();
        assert!(wait_for_players(&manager, &entry.id, &["Alex"], WAIT).await);
        let live_players = manager.live_players(&entry.id).await;
        assert_eq!(live_players.len(), 1);
        assert_eq!(live_players[0].name, "Alex");
        assert!(live_players[0].joined_at <= Instant::now());
        manager.send_command(&entry.id, "overload").await.unwrap();
        assert!(wait_for_console(&manager, &entry.id, "Can't keep up!", WAIT).await);
        let targets = manager.telemetry_targets().await;
        assert!(targets
            .iter()
            .find(|target| target.server_id == entry.id)
            .unwrap()
            .last_overload
            .is_some());
        manager.send_command(&entry.id, "leave").await.unwrap();
        assert!(wait_for_players(&manager, &entry.id, &[], WAIT).await);

        manager.stop_server(&entry.id).await.unwrap();
        assert_status_event(&mut events, ServerStatus::Stopping).await;
        assert_status_event(&mut events, ServerStatus::Stopped).await;
        assert_eq!(manager.status(&entry.id).await, ServerStatus::Stopped);
        assert!(!manager.has_active_servers());
        assert!(manager.console_tail(&entry.id, 1).await[0]
            .message
            .contains("Stopping server"));
        assert!(matches!(
            manager.send_command(&entry.id, "list").await,
            Err(BeebError::ServerNotRunning { .. })
        ));
        assert!(matches!(
            manager.stop_server(&entry.id).await,
            Err(BeebError::ServerNotRunning { .. })
        ));

        let stored = registry.get_server(&entry.id).unwrap();
        assert!(stored.last_started_at.is_some());
        assert!(stored.last_stopped_at.is_some());
        assert!(!manager
            .console_tail(&entry.id, CONSOLE_BUFFER_LIMIT)
            .await
            .is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn unexpected_nonzero_exit_is_crashed_and_restart_recovers() {
        let temp = TempDir::new();
        let (registry, manager) = new_manager(&temp);
        let root = temp.path().join("crash");
        let entry = add_custom_server(&registry, &root, "Crash Server", fake_script_body());

        manager.start_server(&entry.id).await.unwrap();
        assert!(wait_for_status(&manager, &entry.id, ServerStatus::Online, WAIT).await);
        manager.send_command(&entry.id, "crash").await.unwrap();
        assert!(wait_for_status(&manager, &entry.id, ServerStatus::Crashed, WAIT).await);
        assert!(!manager.has_active_servers());
        assert!(registry
            .get_server(&entry.id)
            .unwrap()
            .last_stopped_at
            .is_some());
        assert!(matches!(
            manager.stop_server(&entry.id).await,
            Err(BeebError::ServerNotRunning { .. })
        ));

        manager.start_server(&entry.id).await.unwrap();
        assert!(wait_for_status(&manager, &entry.id, ServerStatus::Online, WAIT).await);
        manager.restart_server(&entry.id).await.unwrap();
        assert!(wait_for_status(&manager, &entry.id, ServerStatus::Online, WAIT).await);
        assert_eq!(manager.active_servers().await.len(), 1);
        manager.stop_server(&entry.id).await.unwrap();
        assert_eq!(manager.status(&entry.id).await, ServerStatus::Stopped);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn stop_timeout_force_kills_the_tree_and_marks_stopped() {
        let temp = TempDir::new();
        let registry = Registry::load(temp.path().join("config")).unwrap();
        let manager =
            ProcessManager::with_stop_timeout(registry.clone(), Duration::from_millis(250));
        let root = temp.path().join("stuck server");
        let entry = add_custom_server(
            &registry,
            &root,
            "Stuck Server",
            ignoring_stop_script_body(),
        );

        manager.start_server(&entry.id).await.unwrap();
        assert!(wait_for_status(&manager, &entry.id, ServerStatus::Online, WAIT).await);
        let started = Instant::now();
        manager.stop_server(&entry.id).await.unwrap();
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(manager.status(&entry.id).await, ServerStatus::Stopped);
        assert!(!manager.has_active_servers());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn graceful_stop_all_stops_every_server_and_shutdown_blocks_new_starts() {
        let temp = TempDir::new();
        let (registry, manager) = new_manager(&temp);
        let first = add_custom_server(
            &registry,
            &temp.path().join("first"),
            "First",
            fake_script_body(),
        );
        let second = add_custom_server(
            &registry,
            &temp.path().join("second"),
            "Second",
            fake_script_body(),
        );

        manager.start_server(&first.id).await.unwrap();
        manager.start_server(&second.id).await.unwrap();
        assert!(wait_for_status(&manager, &first.id, ServerStatus::Online, WAIT).await);
        assert!(wait_for_status(&manager, &second.id, ServerStatus::Online, WAIT).await);
        assert_eq!(manager.active_servers().await.len(), 2);

        manager.begin_shutdown();
        manager.graceful_stop_all().await.unwrap();
        assert_eq!(manager.status(&first.id).await, ServerStatus::Stopped);
        assert_eq!(manager.status(&second.id).await, ServerStatus::Stopped);
        assert!(!manager.has_active_servers());
        assert!(manager.active_servers().await.is_empty());
        assert!(matches!(
            manager.start_server(&first.id).await,
            Err(BeebError::LaunchFailed { .. })
        ));

        manager.cancel_shutdown();
        manager.start_server(&first.id).await.unwrap();
        assert!(wait_for_status(&manager, &first.id, ServerStatus::Online, WAIT).await);
        manager.stop_server(&first.id).await.unwrap();
    }

    #[tokio::test]
    async fn console_batches_lines_and_enforces_the_ring_buffer_limit() {
        let temp = TempDir::new();
        let registry = Registry::load(temp.path().join("config")).unwrap();
        let manager = ProcessManager::new(registry);
        manager
            .inner
            .state
            .lock()
            .await
            .insert("batched".to_string(), ServerRuntime::new());
        let (tx, rx) = mpsc::channel(16);
        tx.try_send(Ingest::Raw("one".to_string())).unwrap();
        tx.try_send(Ingest::Raw("two".to_string())).unwrap();
        tx.try_send(Ingest::Raw("three".to_string())).unwrap();
        let mut events = manager.subscribe();
        let collector = tokio::spawn(collect_lines(manager.clone(), "batched".to_string(), rx));

        let event = tokio::time::timeout(Duration::from_millis(800), events.recv())
            .await
            .unwrap()
            .unwrap();
        match event {
            ServerEvent::Console(batch) => {
                assert_eq!(batch.server_id, "batched");
                assert_eq!(batch.lines.len(), 3);
                assert_eq!(batch.lines[0].message, "one");
                assert_eq!(batch.lines[2].message, "three");
            }
            other => panic!("unexpected event: {other:?}"),
        }
        tx.send(Ingest::Shutdown).await.unwrap();
        collector.await.unwrap();
        assert_eq!(manager.console_tail("batched", 10).await.len(), 3);

        let mut runtime = ServerRuntime::new();
        for index in 0..(CONSOLE_BUFFER_LIMIT + 5) {
            push_console_line(
                &mut runtime,
                ConsoleLine {
                    timestamp: None,
                    level: ConsoleLevel::Info,
                    message: index.to_string(),
                },
            );
        }
        assert_eq!(runtime.console.len(), CONSOLE_BUFFER_LIMIT);
        assert_eq!(runtime.console.front().unwrap().message, "5");
        assert_eq!(
            runtime.console.back().unwrap().message,
            (CONSOLE_BUFFER_LIMIT + 4).to_string()
        );
    }

    #[test]
    fn parses_console_formats_and_detects_readiness_and_players() {
        let vanilla = parse_console_line(
            "[12:34:56] [Server thread/INFO]: Done (3.214s)! For help, type \"help\"",
        );
        assert_eq!(vanilla.timestamp.as_deref(), Some("12:34:56"));
        assert_eq!(vanilla.level, ConsoleLevel::Info);
        assert_eq!(vanilla.message, "Done (3.214s)! For help, type \"help\"");
        assert!(readiness_message(&vanilla.message, ServerLoader::Paper));

        let forge = parse_console_line(
            "[12:34:56] [Server thread/WARN] [minecraft/MinecraftServer]: Can't keep up! Is the server overloaded?",
        );
        assert_eq!(forge.level, ConsoleLevel::Warn);
        assert_eq!(forge.message, "Can't keep up! Is the server overloaded?");
        assert!(forge.message.contains("Can't keep up!"));

        let log4j = parse_console_line("[12:34:56 ERROR]: Boom");
        assert_eq!(log4j.timestamp.as_deref(), Some("12:34:56"));
        assert_eq!(log4j.level, ConsoleLevel::Error);
        assert_eq!(log4j.message, "Boom");

        let bungee = parse_console_line("[12:34:56] [INFO] Listening on /0.0.0.0:25577");
        assert_eq!(bungee.level, ConsoleLevel::Info);
        assert_eq!(bungee.message, "Listening on /0.0.0.0:25577");
        assert!(readiness_message(&bungee.message, ServerLoader::BungeeCord));
        assert!(!readiness_message(&bungee.message, ServerLoader::Vanilla));

        let plain = parse_console_line("custom script output");
        assert_eq!(plain.timestamp, None);
        assert_eq!(plain.level, ConsoleLevel::Info);
        assert_eq!(plain.message, "custom script output");

        let chat = parse_console_line("[12:34:56] [Server thread/INFO]: [Not Secure] <Alex> hello");
        assert_eq!(chat.message, "[Not Secure] <Alex> hello");

        assert_eq!(
            player_join_name("Alex joined the game").as_deref(),
            Some("Alex")
        );
        assert_eq!(
            player_leave_name("Alex_1 left the game").as_deref(),
            Some("Alex_1")
        );
        assert_eq!(player_join_name("Someone joined the game late"), None);
    }

    fn java_entry(root: &Path, name: &str, target: LaunchTarget) -> ServerEntry {
        let mut entry = ServerEntry::new(
            name,
            root,
            target,
            ServerLoader::Paper,
            Some("1.21.1".into()),
        );
        entry.id = "test-server".to_string();
        entry.memory_gb = 2;
        entry
    }

    fn arg_strings(plan: &LaunchPlan) -> Vec<String> {
        plan.args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn builds_aikar_default_and_zgc_java_commands() {
        let temp = TempDir::new();
        let root = temp.path().join("server");
        fs::create_dir_all(&root).unwrap();
        let jar = root.join("server.jar");
        fs::write(&jar, b"jar").unwrap();
        let mut entry = java_entry(
            &root,
            "Jar Server",
            LaunchTarget::Jar {
                jar_path: jar.clone(),
            },
        );
        let java = Path::new("fake-java");

        let plan = plan_java_launch(&entry, java, 21).unwrap();
        let args = arg_strings(&plan);
        assert_eq!(plan.program, java);
        assert_eq!(args[0], "-Xms2G");
        assert_eq!(args[1], "-Xmx2G");
        assert!(args.contains(&"-XX:+UseG1GC".to_string()));
        let jar_flag = args.iter().position(|arg| arg == "-jar").unwrap();
        assert_eq!(args[jar_flag + 1], jar.to_string_lossy());
        assert_eq!(args.last().unwrap(), "nogui");

        entry.gc_preset = GcPreset::GenerationalZGC;
        let zgc21 = arg_strings(&plan_java_launch(&entry, java, 21).unwrap());
        assert!(zgc21.contains(&"-XX:+UseZGC".to_string()));
        assert!(zgc21.contains(&"-XX:+ZGenerational".to_string()));
        let zgc24 = arg_strings(&plan_java_launch(&entry, java, 24).unwrap());
        assert!(zgc24.contains(&"-XX:+UseZGC".to_string()));
        assert!(!zgc24.contains(&"-XX:+ZGenerational".to_string()));
        assert!(matches!(
            plan_java_launch(&entry, java, 17),
            Err(BeebError::LaunchFailed { .. })
        ));

        entry.gc_preset = GcPreset::DefaultJvm;
        let default_args = arg_strings(&plan_java_launch(&entry, java, 21).unwrap());
        assert!(default_args.contains(&"-Xmx2G".to_string()));
        assert!(!default_args.contains(&"-Xms2G".to_string()));
        assert!(!default_args.contains(&"-XX:+UseG1GC".to_string()));
    }

    #[test]
    fn forge_plan_merges_user_jvm_args_and_filters_managed_flags() {
        let temp = TempDir::new();
        let root = temp.path().join("forge server");
        let args_dir = root.join("libraries").join("net").join("neoforged");
        fs::create_dir_all(&args_dir).unwrap();
        let args_file = args_dir.join("win_args.txt");
        fs::write(&args_file, "main class\n").unwrap();
        fs::write(
            root.join("user_jvm_args.txt"),
            "# user args\n-Xmx4G -Xms4G\n-XX:+UseG1GC\n-Dfoo=\"hello world\"\n-Dbar=baz # trailing comment\n",
        )
        .unwrap();

        let mut entry = java_entry(
            &root,
            "Forge Server",
            LaunchTarget::ForgeArgsFile {
                args_file: args_file.clone(),
            },
        );
        entry.gc_preset = GcPreset::GenerationalZGC;
        entry.custom_jvm_flags = vec!["-Dcustom=1".to_string(), String::new()];

        let plan = plan_java_launch(&entry, Path::new("java"), 21).unwrap();
        let args = arg_strings(&plan);
        assert_eq!(args.iter().filter(|arg| *arg == "-Xmx2G").count(), 1);
        assert_eq!(args.iter().filter(|arg| *arg == "-Xms2G").count(), 1);
        assert!(!args.iter().any(|arg| arg.contains("4G")));
        assert!(!args.iter().any(|arg| arg == "-XX:+UseG1GC"));
        assert!(args.contains(&"-Dfoo=hello world".to_string()));
        assert!(args.contains(&"-Dbar=baz".to_string()));
        assert!(args.contains(&"-Dcustom=1".to_string()));
        assert!(!args.iter().any(|arg| arg.is_empty()));

        let argfile = args
            .iter()
            .find(|arg| arg.starts_with('@'))
            .expect("args file argument");
        assert_eq!(argfile, &format!("@{}", args_file.display()));
        let argfile_index = args.iter().position(|arg| arg == argfile).unwrap();
        let target_flag_index = args.iter().position(|arg| arg == "-Dcustom=1").unwrap();
        assert!(target_flag_index < argfile_index);
        assert_eq!(args.last().unwrap(), "nogui");
    }

    #[test]
    fn custom_script_plan_has_no_java_or_jvm_flags() {
        let temp = TempDir::new();
        let root = temp.path().join("scripts with spaces");
        fs::create_dir_all(&root).unwrap();
        let file_name = if cfg!(windows) {
            "run server.bat"
        } else {
            "run server.sh"
        };
        let script = root.join(file_name);
        fs::write(&script, "echo hi\n").unwrap();
        let mut entry = java_entry(
            &root,
            "Script Server",
            LaunchTarget::CustomScript {
                script_path: script.clone(),
            },
        );
        entry.java_path_override = Some(root.join("missing-java"));
        let plan = plan_launch(&entry).unwrap();
        let rendered = arg_strings(&plan);
        assert!(!rendered.iter().any(|arg| arg.starts_with("-X")));
        assert!(!rendered.contains(&"nogui".to_string()));

        #[cfg(windows)]
        {
            assert_eq!(plan.program, PathBuf::from("cmd.exe"));
            assert_eq!(rendered, vec!["/D", "/S", "/C"]);
            assert_eq!(
                plan.raw_args[0].to_string_lossy(),
                format!("\"\"{}\"\"", script.display())
            );
        }
        #[cfg(not(windows))]
        {
            assert_eq!(plan.program, PathBuf::from("sh"));
            assert_eq!(rendered, vec![script.to_string_lossy().into_owned()]);
            assert!(plan.raw_args.is_empty());
        }

        let missing = root.join("missing script");
        entry.launch_target = LaunchTarget::CustomScript {
            script_path: missing,
        };
        assert!(matches!(
            plan_launch(&entry),
            Err(BeebError::LaunchFailed { .. })
        ));

        entry.java_path_override = Some(root.join("missing-java"));
        let jar_entry = java_entry(
            &root,
            "Bad Override",
            LaunchTarget::Jar {
                jar_path: root.join("server.jar"),
            },
        );
        fs::write(root.join("server.jar"), b"jar").unwrap();
        let mut jar_entry = jar_entry;
        jar_entry.java_path_override = Some(root.join("missing-java"));
        assert!(matches!(
            plan_launch(&jar_entry),
            Err(BeebError::LaunchFailed { .. })
        ));
    }

    #[tokio::test]
    async fn reads_latest_log_tail_and_handles_missing_files() {
        let temp = TempDir::new();
        let (registry, manager) = new_manager(&temp);
        let root = temp.path().join("logs server");
        let entry = add_custom_server(&registry, &root, "Logs", fake_script_body());

        assert!(manager.read_latest_log(&entry.id, 10).unwrap().is_empty());

        let logs = root.join("logs");
        fs::create_dir_all(&logs).unwrap();
        let mut content = String::new();
        for index in 0..3_000 {
            content.push_str(&format!("[12:00:00] [Server thread/INFO]: line {index}\n"));
        }
        fs::write(logs.join("latest.log"), content).unwrap();

        let tail = manager.read_latest_log(&entry.id, 3).unwrap();
        assert_eq!(tail.len(), 3);
        assert_eq!(tail[0].message, "line 2997");
        assert_eq!(tail[2].message, "line 2999");
        assert_eq!(tail[2].level, ConsoleLevel::Info);
        assert_eq!(tail[2].timestamp.as_deref(), Some("12:00:00"));
        assert!(manager.read_latest_log(&entry.id, 0).unwrap().is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn telemetry_tick_emits_os_metrics_and_honest_fallbacks() {
        let temp = TempDir::new();
        let (registry, manager) = new_manager(&temp);
        let root = temp.path().join("telemetry server");
        let entry = add_custom_server(&registry, &root, "Telemetry", fake_script_body());
        fs::write(
            root.join("server.properties"),
            "server-port=1\nmax-players=7\n",
        )
        .unwrap();
        let mut events = manager.subscribe();
        manager.start_server(&entry.id).await.unwrap();
        assert!(wait_for_status(&manager, &entry.id, ServerStatus::Online, WAIT).await);

        let sampler = Arc::new(StdMutex::new(SysinfoSampler::new()));
        telemetry_tick(&manager, &sampler).await;
        let snapshot = assert_telemetry_event(&mut events).await;
        assert_eq!(snapshot.server_id, entry.id);
        assert_eq!(snapshot.players_online, Some(0));
        assert_eq!(snapshot.max_players, Some(7));
        assert_eq!(snapshot.tps, None);
        assert!(!snapshot.overloaded);
        assert!(snapshot.logical_cores >= 1);
        assert!(snapshot.memory_bytes.is_some());
        assert!(snapshot.cpu_percent.is_none());

        tokio::time::sleep(Duration::from_millis(300)).await;
        telemetry_tick(&manager, &sampler).await;
        let second = assert_telemetry_event(&mut events).await;
        assert!(second.cpu_percent.is_some());
        assert!(second.memory_bytes.is_some());

        manager.stop_server(&entry.id).await.unwrap();
    }
}
