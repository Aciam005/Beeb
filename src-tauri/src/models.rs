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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimpleServerProperties {
    pub motd: String,
    pub server_port: u16,
    pub max_players: u32,
    pub gamemode: String,
    pub difficulty: String,
    pub view_distance: u32,
    pub level_seed: String,
    pub white_list: bool,
    pub online_mode: bool,
    pub pvp: bool,
    pub enable_command_block: bool,
    pub level_name: String,
    pub enable_rcon: bool,
    pub rcon_port: u16,
}

impl Default for SimpleServerProperties {
    fn default() -> Self {
        Self {
            motd: "A Minecraft Server".to_string(),
            server_port: 25565,
            max_players: 20,
            gamemode: "survival".to_string(),
            difficulty: "easy".to_string(),
            view_distance: 10,
            level_seed: String::new(),
            white_list: false,
            online_mode: true,
            pvp: true,
            enable_command_block: false,
            level_name: "world".to_string(),
            enable_rcon: false,
            rcon_port: 25575,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerAction {
    Op,
    Deop,
    Kick,
    Ban,
    Pardon,
    WhitelistAdd,
    WhitelistRemove,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlinePlayer {
    pub name: String,
    pub uuid: Option<String>,
    pub is_op: bool,
    pub session_seconds: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhitelistEntry {
    pub uuid: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperatorEntry {
    pub uuid: String,
    pub name: String,
    pub level: u32,
    pub bypasses_player_limit: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BannedPlayerEntry {
    pub uuid: String,
    pub name: String,
    pub created: String,
    pub source: String,
    pub expires: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayersSnapshot {
    pub online: Vec<OnlinePlayer>,
    pub whitelist: Vec<WhitelistEntry>,
    pub operators: Vec<OperatorEntry>,
    pub banned: Vec<BannedPlayerEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModFolder {
    Mods,
    Plugins,
}

impl ModFolder {
    pub fn dir_name(self) -> &'static str {
        match self {
            Self::Mods => "mods",
            Self::Plugins => "plugins",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModFolderInfo {
    pub kind: ModFolder,
    pub path: PathBuf,
    pub exists: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModEntry {
    pub file_name: String,
    pub display_name: String,
    pub version: Option<String>,
    pub size_bytes: u64,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModListing {
    pub folders: Vec<ModFolderInfo>,
    pub selected: Option<ModFolder>,
    pub entries: Vec<ModEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupKind {
    Auto,
    Manual,
    PreRestore,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupSnapshot {
    pub file_name: String,
    pub kind: BackupKind,
    pub created_at: DateTime<Utc>,
    pub size_bytes: u64,
    pub level_name: String,
    pub folders: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupOperation {
    Backup,
    Restore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupPhase {
    Preparing,
    Saving,
    Archiving,
    Stopping,
    SafetyCopy,
    Extracting,
    Restarting,
    Completed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackupProgressEvent {
    pub server_id: String,
    pub operation: BackupOperation,
    pub phase: BackupPhase,
    pub fraction: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreResult {
    pub safety_backup: Option<String>,
    pub was_running: bool,
    pub restarted: bool,
    pub restart_error: Option<String>,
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

    #[error("Server is busy with another operation: {id}")]
    ServerBusy { id: String },

    #[error("Could not resolve a UUID for player {name}; the player has never joined this server")]
    PlayerUuidUnknown { name: String },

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
