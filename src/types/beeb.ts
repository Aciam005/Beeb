// TypeScript mirrors of the serializable models in src-tauri/src/models.rs.
// Field names and enum wire values intentionally match serde's output.

export interface ServerEntry {
  id: string;
  name: string;
  root_dir: string;
  launch_target: LaunchTarget;
  loader: ServerLoader;
  mc_version: string | null;
  java_path_override: string | null;
  memory_gb: number;
  gc_preset: GcPreset;
  custom_jvm_flags: string[];
  backup_policy: BackupPolicy;
  rcon_telemetry_enabled: boolean;
  last_started_at: string | null;
  last_stopped_at: string | null;
}

export type LaunchTarget =
  | { type: "jar"; jar_path: string }
  | { type: "forge_args_file"; args_file: string }
  | { type: "custom_script"; script_path: string };

export type ServerLoader =
  | "vanilla"
  | "paper"
  | "purpur"
  | "spigot"
  | "fabric"
  | "quilt"
  | "forge"
  | "neoforge"
  | "velocity"
  | "bungeecord"
  | "custom";

export type GcPreset = "aikar_g1gc" | "generational_zgc" | "default_jvm";

export interface BackupPolicy {
  enabled: boolean;
  interval_hours: number;
  retention_count: number;
}

export type ServerStatus = "stopped" | "starting" | "online" | "stopping" | "crashed";

export type ConsoleLevel = "info" | "warn" | "error" | "cmd";

export interface ConsoleLine {
  timestamp: string | null;
  level: ConsoleLevel;
  message: string;
}

export interface ServerConsoleEvent {
  server_id: string;
  lines: ConsoleLine[];
}

export interface ServerStatusEvent {
  server_id: string;
  status: ServerStatus;
}

export interface TelemetrySnapshot {
  server_id: string;
  cpu_percent: number | null;
  memory_bytes: number | null;
  logical_cores: number;
  uptime_seconds: number;
  players_online: number | null;
  max_players: number | null;
  player_names: string[];
  tps: number | null;
  overloaded: boolean;
}

export interface JavaInstallation {
  path: string;
  version: string;
  major: number;
  vendor: string;
  source: string;
}

export interface DetectedServerInfo {
  root_dir: string;
  launch_target: LaunchTarget;
  loader: ServerLoader;
  mc_version: string | null;
  has_mods_dir: boolean;
  has_plugins_dir: boolean;
  eula_accepted: boolean;
  server_port: number;
  max_players: number;
  level_name: string;
  suggested_name: string;
}

export interface SimpleServerProperties {
  motd: string;
  server_port: number;
  max_players: number;
  gamemode: string;
  difficulty: string;
  view_distance: number;
  level_seed: string;
  white_list: boolean;
  online_mode: boolean;
  pvp: boolean;
  enable_command_block: boolean;
  level_name: string;
  enable_rcon: boolean;
  rcon_port: number;
}

export type PlayerAction =
  | "op"
  | "deop"
  | "kick"
  | "ban"
  | "pardon"
  | "whitelist_add"
  | "whitelist_remove";

export interface OnlinePlayer {
  name: string;
  uuid: string | null;
  is_op: boolean;
  session_seconds: number | null;
}

export interface WhitelistEntry {
  uuid: string;
  name: string;
}

export interface OperatorEntry {
  uuid: string;
  name: string;
  level: number;
  bypasses_player_limit: boolean;
}

export interface BannedPlayerEntry {
  uuid: string;
  name: string;
  created: string;
  source: string;
  expires: string;
  reason: string;
}

export interface PlayersSnapshot {
  online: OnlinePlayer[];
  whitelist: WhitelistEntry[];
  operators: OperatorEntry[];
  banned: BannedPlayerEntry[];
}

export type ModFolder = "mods" | "plugins";

export interface ModFolderInfo {
  kind: ModFolder;
  path: string;
  exists: boolean;
}

export interface ModEntry {
  file_name: string;
  display_name: string;
  version: string | null;
  size_bytes: number;
  enabled: boolean;
}

export interface ModListing {
  folders: ModFolderInfo[];
  selected: ModFolder | null;
  entries: ModEntry[];
}

export type BackupKind = "auto" | "manual" | "pre_restore";

export interface BackupSnapshot {
  file_name: string;
  kind: BackupKind;
  created_at: string;
  size_bytes: number;
  level_name: string;
  folders: string[];
}

export type BackupOperation = "backup" | "restore";

export type BackupPhase =
  | "preparing"
  | "saving"
  | "archiving"
  | "stopping"
  | "safety_copy"
  | "extracting"
  | "restarting"
  | "completed"
  | "failed";

export interface BackupProgressEvent {
  server_id: string;
  operation: BackupOperation;
  phase: BackupPhase;
  fraction: number | null;
}

export interface RestoreResult {
  safety_backup: string | null;
  was_running: boolean;
  restarted: boolean;
  restart_error: string | null;
}

export type Theme = "light" | "dark" | "system";

export interface AppSettings {
  theme: Theme;
  inspector_collapsed: boolean;
  minimize_to_tray: boolean;
}

export type BeebError =
  | { kind: "eula_not_accepted"; server_id: string }
  | { kind: "server_not_found"; id: string }
  | { kind: "server_already_registered"; root_dir: string }
  | { kind: "server_running"; id: string }
  | { kind: "server_not_running"; id: string }
  | { kind: "server_busy"; id: string }
  | { kind: "player_uuid_unknown"; name: string }
  | { kind: "launch_failed"; server_id: string; message: string }
  | { kind: "process_control_failed"; server_id: string; message: string }
  | { kind: "invalid_input"; message: string }
  | { kind: "path_not_found"; path: string }
  | { kind: "unsupported_launch_file"; path: string }
  | { kind: "invalid_archive"; path: string; message: string }
  | { kind: "unsafe_delete_target"; path: string; reason: string }
  | { kind: "delete_files_failed"; id: string; path: string; message: string }
  | { kind: "io"; message: string }
  | { kind: "json"; message: string };
