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

#[tauri::command]
pub async fn kill_server(
    server_id: String,
    manager: State<'_, ProcessManager>,
    gate: State<'_, OperationGate>,
) -> Result<(), BeebError> {
    let _guard = gate.try_acquire_or_busy(&server_id)?;
    manager.kill_server(&server_id).await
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
