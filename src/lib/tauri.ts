import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AppSettings,
  BackupPolicy,
  BackupProgressEvent,
  BackupSnapshot,
  BeebError,
  ConsoleLine,
  DetectedServerInfo,
  JavaInstallation,
  ModFolder,
  ModListing,
  PlayerAction,
  PlayersSnapshot,
  RestoreResult,
  ServerConsoleEvent,
  ServerEntry,
  ServerStatus,
  ServerStatusEvent,
  SimpleServerProperties,
  TelemetrySnapshot,
} from "../types/beeb";

// Registry & settings

export function listServers(): Promise<ServerEntry[]> {
  return invoke<ServerEntry[]>("list_servers");
}

export function addServer(entry: ServerEntry): Promise<ServerEntry> {
  return invoke<ServerEntry>("add_server", { entry });
}

export function updateServer(entry: ServerEntry): Promise<ServerEntry> {
  return invoke<ServerEntry>("update_server", { entry });
}

export function reorderServers(ids: string[]): Promise<ServerEntry[]> {
  return invoke<ServerEntry[]>("reorder_servers", { ids });
}

export function removeServer(serverId: string, deleteFiles: boolean): Promise<void> {
  return invoke<void>("remove_server", { serverId, deleteFiles });
}

export function getSettings(): Promise<AppSettings> {
  return invoke<AppSettings>("get_settings");
}

export function saveSettings(settings: AppSettings): Promise<AppSettings> {
  return invoke<AppSettings>("save_settings", { settings });
}

// Java discovery & server detector

export function discoverJava(): Promise<JavaInstallation[]> {
  return invoke<JavaInstallation[]>("discover_java");
}

export function probeJava(path: string): Promise<JavaInstallation | null> {
  return invoke<JavaInstallation | null>("probe_java", { path });
}

export function detectServer(path: string): Promise<DetectedServerInfo> {
  return invoke<DetectedServerInfo>("detect_server", { path });
}

// Process lifecycle, console & status

export function startServer(serverId: string): Promise<void> {
  return invoke<void>("start_server", { serverId });
}

export function acceptEula(serverId: string): Promise<void> {
  return invoke<void>("accept_eula", { serverId });
}

export function stopServer(serverId: string): Promise<void> {
  return invoke<void>("stop_server", { serverId });
}

export function killServer(serverId: string): Promise<void> {
  return invoke<void>("kill_server", { serverId });
}

export function restartServer(serverId: string): Promise<void> {
  return invoke<void>("restart_server", { serverId });
}

export function sendCommand(serverId: string, command: string): Promise<void> {
  return invoke<void>("send_command", { serverId, command });
}

export function getServerStatus(serverId: string): Promise<ServerStatus> {
  return invoke<ServerStatus>("get_server_status", { serverId });
}

export function listServerStatuses(): Promise<ServerStatusEvent[]> {
  return invoke<ServerStatusEvent[]>("list_server_statuses");
}

export function getConsoleTail(serverId: string, maxLines: number): Promise<ConsoleLine[]> {
  return invoke<ConsoleLine[]>("get_console_tail", { serverId, maxLines });
}

export function readLatestLog(serverId: string, maxLines: number): Promise<ConsoleLine[]> {
  return invoke<ConsoleLine[]>("read_latest_log", { serverId, maxLines });
}

// server.properties

export function getSimpleProperties(serverId: string): Promise<SimpleServerProperties> {
  return invoke<SimpleServerProperties>("get_simple_properties", { serverId });
}

export function saveSimpleProperties(
  serverId: string,
  properties: SimpleServerProperties,
): Promise<SimpleServerProperties> {
  return invoke<SimpleServerProperties>("save_simple_properties", { serverId, properties });
}

export function getRawProperties(serverId: string): Promise<string> {
  return invoke<string>("get_raw_properties", { serverId });
}

export function saveRawProperties(serverId: string, content: string): Promise<void> {
  return invoke<void>("save_raw_properties", { serverId, content });
}

// Players & permissions

export function listPlayers(serverId: string): Promise<PlayersSnapshot> {
  return invoke<PlayersSnapshot>("list_players", { serverId });
}

export function playerAction(
  serverId: string,
  action: PlayerAction,
  playerName: string,
): Promise<PlayersSnapshot> {
  return invoke<PlayersSnapshot>("player_action", { serverId, action, playerName });
}

// Mods & plugins

export function listMods(serverId: string, folder?: ModFolder | null): Promise<ModListing> {
  return invoke<ModListing>("list_mods", { serverId, folder: folder ?? null });
}

export function toggleMod(
  serverId: string,
  folder: ModFolder,
  fileName: string,
): Promise<ModListing> {
  return invoke<ModListing>("toggle_mod", { serverId, folder, fileName });
}

export function installModFiles(
  serverId: string,
  folder: ModFolder,
  sourcePaths: string[],
): Promise<ModListing> {
  return invoke<ModListing>("install_mod_files", { serverId, folder, sourcePaths });
}

export function deleteMod(
  serverId: string,
  folder: ModFolder,
  fileName: string,
): Promise<ModListing> {
  return invoke<ModListing>("delete_mod", { serverId, folder, fileName });
}

// World backups & restore

export function listBackups(serverId: string): Promise<BackupSnapshot[]> {
  return invoke<BackupSnapshot[]>("list_backups", { serverId });
}

export function createBackup(serverId: string): Promise<BackupSnapshot> {
  return invoke<BackupSnapshot>("create_backup", { serverId });
}

export function restoreBackup(serverId: string, fileName: string): Promise<RestoreResult> {
  return invoke<RestoreResult>("restore_backup", { serverId, fileName });
}

export function deleteBackup(serverId: string, fileName: string): Promise<void> {
  return invoke<void>("delete_backup", { serverId, fileName });
}

export function updateBackupPolicy(
  serverId: string,
  policy: BackupPolicy,
): Promise<ServerEntry> {
  return invoke<ServerEntry>("update_backup_policy", { serverId, policy });
}

// Events

function subscribe<T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (message) => handler(message.payload));
}

export function onServerConsole(
  handler: (payload: ServerConsoleEvent) => void,
): Promise<UnlistenFn> {
  return subscribe("server:console", handler);
}

export function onServerStatus(
  handler: (payload: ServerStatusEvent) => void,
): Promise<UnlistenFn> {
  return subscribe("server:status", handler);
}

export function onServerTelemetry(
  handler: (payload: TelemetrySnapshot) => void,
): Promise<UnlistenFn> {
  return subscribe("server:telemetry", handler);
}

export function onBackupProgress(
  handler: (payload: BackupProgressEvent) => void,
): Promise<UnlistenFn> {
  return subscribe("backup:progress", handler);
}

// Errors

export function isBeebError(error: unknown): error is BeebError {
  return (
    typeof error === "object" &&
    error !== null &&
    typeof (error as { kind?: unknown }).kind === "string"
  );
}

export function beebErrorMessage(error: unknown): string {
  if (isBeebError(error)) {
    const e = error as BeebError;
    switch (e.kind) {
      case "eula_not_accepted":
        return `EULA has not been accepted for server ${e.server_id}.`;
      case "server_not_found":
        return `Server not found: ${e.id}`;
      case "server_already_registered":
        return `Server is already registered: ${e.root_dir}`;
      case "server_running":
        return `Server is currently running: ${e.id}`;
      case "server_not_running":
        return `Server is not running: ${e.id}`;
      case "server_busy":
        return `Server is busy with another operation: ${e.id}`;
      case "player_uuid_unknown":
        return `Could not resolve a UUID for player ${e.name}; the player has never joined this server.`;
      case "launch_failed":
        return `Failed to start server ${e.server_id}: ${e.message}`;
      case "process_control_failed":
        return `Failed to control server ${e.server_id}: ${e.message}`;
      case "invalid_input":
        return `Invalid input: ${e.message}`;
      case "path_not_found":
        return `Path not found: ${e.path}`;
      case "unsupported_launch_file":
        return `Unsupported launch file: ${e.path}`;
      case "invalid_archive":
        return `Invalid archive ${e.path}: ${e.message}`;
      case "unsafe_delete_target":
        return `Unsafe delete target ${e.path}: ${e.reason}`;
      case "delete_files_failed":
        return `Failed to delete files for server ${e.id} (${e.path}): ${e.message}`;
      case "io":
        return `I/O error: ${e.message}`;
      case "json":
        return `JSON error: ${e.message}`;
    }
  }
  if (error instanceof Error) {
    return error.message;
  }
  return typeof error === "string" ? error : "Unexpected error.";
}
