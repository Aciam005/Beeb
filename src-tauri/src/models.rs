use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEntry {
    pub id: String,
    pub name: String,
    pub root_dir: PathBuf,
    pub launch_target: LaunchTarget,
    pub loader: ServerLoader,
    pub mc_version: Option<String>,
    pub java_path_override: Option<PathBuf>,
    pub memory_gb: u32,
    pub gc_preset: GcPreset,
    pub custom_jvm_flags: Vec<String>,
    pub backup_policy: BackupPolicy,
    pub rcon_telemetry_enabled: bool,
    pub last_started_at: Option<DateTime<Utc>>,
    pub last_stopped_at: Option<DateTime<Utc>>,
}

impl ServerEntry {
    pub fn new(
        name: impl Into<String>,
        root_dir: impl Into<PathBuf>,
        launch_target: LaunchTarget,
        loader: ServerLoader,
        mc_version: Option<String>,
    ) -> Self {
        Self {
            id: String::new(),
            name: name.into(),
            root_dir: root_dir.into(),
            launch_target,
            loader,
            mc_version,
            java_path_override: None,
            memory_gb: 2,
            gc_preset: GcPreset::default(),
            custom_jvm_flags: Vec::new(),
            backup_policy: BackupPolicy::default(),
            rcon_telemetry_enabled: false,
            last_started_at: None,
            last_stopped_at: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LaunchTarget {
    Jar { jar_path: PathBuf },
    ForgeArgsFile { args_file: PathBuf },
    CustomScript { script_path: PathBuf },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerLoader {
    Vanilla,
    Paper,
    Purpur,
    Spigot,
    Fabric,
    Quilt,
    Forge,
    NeoForge,
    Velocity,
    BungeeCord,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GcPreset {
    #[default]
    #[serde(rename = "aikar_g1gc")]
    AikarG1GC,
    #[serde(rename = "generational_zgc")]
    GenerationalZGC,
    #[serde(rename = "default_jvm")]
    DefaultJvm,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPolicy {
    pub enabled: bool,
    pub interval_hours: u32,
    pub retention_count: u32,
}

impl Default for BackupPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_hours: 6,
            retention_count: 10,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerStatus {
    Stopped,
    Starting,
    Online,
    Stopping,
    Crashed,
}

impl ServerStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Starting | Self::Online | Self::Stopping)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConsoleLevel {
    Info,
    Warn,
    Error,
    Cmd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsoleLine {
    pub timestamp: Option<String>,
    pub level: ConsoleLevel,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerConsoleEvent {
    pub server_id: String,
    pub lines: Vec<ConsoleLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerStatusEvent {
    pub server_id: String,
    pub status: ServerStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub server_id: String,
    pub cpu_percent: Option<f32>,
    pub memory_bytes: Option<u64>,
    pub logical_cores: u32,
    pub uptime_seconds: u64,
    pub players_online: Option<u32>,
    pub max_players: Option<u32>,
    pub player_names: Vec<String>,
    pub tps: Option<f64>,
    pub overloaded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JavaInstallation {
    pub path: PathBuf,
    pub version: String,
    pub major: u32,
    pub vendor: String,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetectedServerInfo {
    pub root_dir: PathBuf,
    pub launch_target: LaunchTarget,
    pub loader: ServerLoader,
    pub mc_version: Option<String>,
    pub has_mods_dir: bool,
    pub has_plugins_dir: bool,
    pub eula_accepted: bool,
    pub server_port: u16,
    pub max_players: u32,
    pub level_name: String,
    pub suggested_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    Dark,
    #[default]
    System,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub theme: Theme,
    pub inspector_collapsed: bool,
    pub minimize_to_tray: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            inspector_collapsed: false,
            minimize_to_tray: true,
        }
    }
}

#[derive(Debug, thiserror::Error, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BeebError {
    #[error("EULA has not been accepted for server {server_id}")]
    EulaNotAccepted { server_id: String },

    #[error("Server not found: {id}")]
    ServerNotFound { id: String },

    #[error("Server is already registered: {root_dir}")]
    ServerAlreadyRegistered { root_dir: String },

    #[error("Server is currently running: {id}")]
    ServerRunning { id: String },

    #[error("Server is not running: {id}")]
    ServerNotRunning { id: String },

    #[error("Failed to start server {server_id}: {message}")]
    LaunchFailed { server_id: String, message: String },

    #[error("Failed to control server {server_id}: {message}")]
    ProcessControlFailed { server_id: String, message: String },

    #[error("Invalid input: {message}")]
    InvalidInput { message: String },

    #[error("Path not found: {path}")]
    PathNotFound { path: String },

    #[error("Unsupported launch file: {path}")]
    UnsupportedLaunchFile { path: String },

    #[error("Invalid archive {path}: {message}")]
    InvalidArchive { path: String, message: String },

    #[error("Unsafe delete target {path}: {reason}")]
    UnsafeDeleteTarget { path: String, reason: String },

    #[error("Failed to delete files for server {id}: {message}")]
    DeleteFilesFailed {
        id: String,
        path: String,
        message: String,
    },

    #[error("I/O error: {message}")]
    Io { message: String },

    #[error("JSON error: {message}")]
    Json { message: String },
}

impl From<std::io::Error> for BeebError {
    fn from(error: std::io::Error) -> Self {
        Self::Io {
            message: error.to_string(),
        }
    }
}

impl From<serde_json::Error> for BeebError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json {
            message: error.to_string(),
        }
    }
}
