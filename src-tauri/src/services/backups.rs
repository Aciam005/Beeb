use crate::models::{
    BackupKind, BackupOperation, BackupPhase, BackupProgressEvent, BackupSnapshot, BeebError,
    RestoreResult, ServerStatus,
};
use crate::services::ops::OperationGate;
use crate::services::process::{ProcessManager, ServerEvent};
use crate::services::properties::{get_simple_properties, validate_level_name};
use crate::services::registry::Registry;
use crate::services::write_json_atomic;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tar::{Archive, Builder, EntryType};
use tokio::sync::broadcast;
use tokio::task::JoinError;
use uuid::Uuid;
use walkdir::WalkDir;

const BACKUPS_DIR: &str = "backups";
const ARCHIVE_SUFFIX: &str = ".tar.gz";
const SCHEDULER_INTERVAL: Duration = Duration::from_secs(60);
const SAVE_WAIT_TIMEOUT: Duration = Duration::from_secs(3);
const WORLD_SUFFIXES: [&str; 3] = ["", "_nether", "_the_end"];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupManifest {
    version: u32,
    kind: BackupKind,
    created_at: DateTime<Utc>,
    level_name: String,
    folders: Vec<String>,
}

struct ArchiveItem {
    path: PathBuf,
    archive_path: PathBuf,
    is_dir: bool,
}

#[derive(Clone)]
pub struct BackupService {
    registry: Registry,
    manager: ProcessManager,
    gate: OperationGate,
    events: broadcast::Sender<BackupProgressEvent>,
}

impl BackupService {
    pub fn new(registry: Registry, manager: ProcessManager, gate: OperationGate) -> Self {
        let (events, _) = broadcast::channel(256);
        Self {
            registry,
            manager,
            gate,
            events,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<BackupProgressEvent> {
        self.events.subscribe()
    }

    fn emit(
        &self,
        server_id: &str,
        operation: BackupOperation,
        phase: BackupPhase,
        fraction: Option<f32>,
    ) {
        let _ = self.events.send(BackupProgressEvent {
            server_id: server_id.to_string(),
            operation,
            phase,
            fraction,
        });
    }

    pub fn list_backups(&self, server_id: &str) -> Result<Vec<BackupSnapshot>, BeebError> {
        let entry = self.registry.get_server(server_id)?;
        list_snapshots(&entry.root_dir)
    }

    pub async fn create_backup(&self, server_id: &str) -> Result<BackupSnapshot, BeebError> {
        let _guard = self.gate.try_acquire_or_busy(server_id)?;
        self.create_backup_locked(server_id, BackupKind::Manual, true)
            .await
    }

    pub async fn restore_backup(
        &self,
        server_id: &str,
        file_name: &str,
    ) -> Result<RestoreResult, BeebError> {
        let _guard = self.gate.try_acquire_or_busy(server_id)?;
        let result = self.restore_backup_locked(server_id, file_name).await;
        if result.is_err() {
            self.emit(
                server_id,
                BackupOperation::Restore,
                BackupPhase::Failed,
                None,
            );
        }
        result
    }

    pub fn delete_backup(&self, server_id: &str, file_name: &str) -> Result<(), BeebError> {
        let _guard = self.gate.try_acquire_or_busy(server_id)?;
        let entry = self.registry.get_server(server_id)?;
        validate_archive_file_name(file_name)?;
        let backups_dir = entry.root_dir.join(BACKUPS_DIR);
        let archive_path = backups_dir.join(file_name);
        if !archive_path.is_file() {
            return Err(BeebError::PathNotFound {
                path: archive_path.display().to_string(),
            });
        }
        remove_snapshot_files(&backups_dir, file_name)
    }

    async fn create_backup_locked(
        &self,
        server_id: &str,
        kind: BackupKind,
        prune_auto: bool,
    ) -> Result<BackupSnapshot, BeebError> {
        let entry = self.registry.get_server(server_id)?;
        self.emit(
            server_id,
            BackupOperation::Backup,
            BackupPhase::Preparing,
            None,
        );
        let status = self.manager.status(server_id).await;
        if matches!(status, ServerStatus::Starting | ServerStatus::Stopping) {
            self.emit(
                server_id,
                BackupOperation::Backup,
                BackupPhase::Failed,
                None,
            );
            return Err(BeebError::ServerBusy {
                id: server_id.to_string(),
            });
        }

        let mut save_guard = None;
        if status == ServerStatus::Online {
            self.emit(
                server_id,
                BackupOperation::Backup,
                BackupPhase::Saving,
                None,
            );
            let mut events = self.manager.subscribe();
            let guard = SaveOnGuard::new(self.manager.clone(), server_id.to_string());
            let commands = async {
                self.manager.send_command(server_id, "save-off").await?;
                self.manager.send_command(server_id, "save-all flush").await
            }
            .await;
            if let Err(error) = commands {
                let mut guard = guard;
                if self
                    .manager
                    .send_command(server_id, "save-on")
                    .await
                    .is_ok()
                {
                    guard.disarm();
                }
                self.emit(
                    server_id,
                    BackupOperation::Backup,
                    BackupPhase::Failed,
                    None,
                );
                return Err(error);
            }
            wait_for_saved_line(server_id, &mut events, SAVE_WAIT_TIMEOUT).await;
            if self.manager.status(server_id).await != ServerStatus::Online {
                let mut guard = guard;
                if self
                    .manager
                    .send_command(server_id, "save-on")
                    .await
                    .is_ok()
                {
                    guard.disarm();
                }
                self.emit(
                    server_id,
                    BackupOperation::Backup,
                    BackupPhase::Failed,
                    None,
                );
                return Err(BeebError::ServerBusy {
                    id: server_id.to_string(),
                });
            }
            save_guard = Some(guard);
        }

        self.emit(
            server_id,
            BackupOperation::Backup,
            BackupPhase::Archiving,
            None,
        );
        let root_dir = entry.root_dir.clone();
        let snapshot_result =
            tokio::task::spawn_blocking(move || create_snapshot_with_level(&root_dir, kind, None))
                .await
                .map_err(join_error)
                .and_then(|result| result);

        if let Some(mut guard) = save_guard {
            if self
                .manager
                .send_command(server_id, "save-on")
                .await
                .is_ok()
            {
                guard.disarm();
            }
        }

        let snapshot = match snapshot_result {
            Ok(snapshot) => snapshot,
            Err(error) => {
                self.emit(
                    server_id,
                    BackupOperation::Backup,
                    BackupPhase::Failed,
                    None,
                );
                return Err(error);
            }
        };

        if prune_auto {
            let root_dir = entry.root_dir.clone();
            let keep = entry.backup_policy.retention_count.max(1);
            let _ =
                tokio::task::spawn_blocking(move || prune_auto_snapshots(&root_dir, keep)).await;
        }

        self.emit(
            server_id,
            BackupOperation::Backup,
            BackupPhase::Completed,
            Some(1.0),
        );
        Ok(snapshot)
    }

    async fn restore_backup_locked(
        &self,
        server_id: &str,
        file_name: &str,
    ) -> Result<RestoreResult, BeebError> {
        let entry = self.registry.get_server(server_id)?;
        self.emit(
            server_id,
            BackupOperation::Restore,
            BackupPhase::Preparing,
            None,
        );
        validate_archive_file_name(file_name)?;
        let backups_dir = entry.root_dir.join(BACKUPS_DIR);
        let archive_path = backups_dir.join(file_name);
        if !archive_path.is_file() {
            return Err(BeebError::PathNotFound {
                path: archive_path.display().to_string(),
            });
        }
        let manifest = read_manifest(&archive_path)?.ok_or_else(|| {
            invalid_archive(
                &archive_path,
                "Backup metadata is missing; this archive cannot be restored safely.",
            )
        })?;
        if let Err(reason) = validate_level_name(&manifest.level_name) {
            return Err(invalid_archive(&archive_path, &reason));
        }
        let current_level =
            get_simple_properties(&entry.root_dir.join("server.properties"))?.level_name;
        validate_level_name(&current_level).map_err(invalid_input)?;

        let archive_for_check = archive_path.clone();
        let manifest_for_check = manifest.clone();
        tokio::task::spawn_blocking(move || {
            preflight_archive(&archive_for_check, &manifest_for_check)
        })
        .await
        .map_err(join_error)??;

        let status = self.manager.status(server_id).await;
        let was_running = status.is_active();
        let mut stopped = false;
        let work_result: Result<Option<String>, BeebError> = async {
            if was_running {
                self.emit(
                    server_id,
                    BackupOperation::Restore,
                    BackupPhase::Stopping,
                    None,
                );
                self.manager.stop_server(server_id).await?;
                stopped = true;
            }

            let root_dir = entry.root_dir.clone();
            let level_for_scan = current_level.clone();
            let has_worlds = tokio::task::spawn_blocking(move || {
                locate_world_folders(&root_dir, &level_for_scan).map(|worlds| !worlds.is_empty())
            })
            .await
            .map_err(join_error)??;
            let safety_backup = if has_worlds {
                self.emit(
                    server_id,
                    BackupOperation::Restore,
                    BackupPhase::SafetyCopy,
                    None,
                );
                let root_dir = entry.root_dir.clone();
                let level_for_copy = current_level.clone();
                let snapshot = tokio::task::spawn_blocking(move || {
                    create_snapshot_with_level(
                        &root_dir,
                        BackupKind::PreRestore,
                        Some(&level_for_copy),
                    )
                })
                .await
                .map_err(join_error)??;
                Some(snapshot.file_name)
            } else {
                None
            };

            self.emit(
                server_id,
                BackupOperation::Restore,
                BackupPhase::Extracting,
                None,
            );
            let root_dir = entry.root_dir.clone();
            let archive_for_extract = archive_path.clone();
            let manifest_for_extract = manifest.clone();
            let target_for_extract = current_level.clone();
            tokio::task::spawn_blocking(move || {
                extract_and_swap(
                    &archive_for_extract,
                    &manifest_for_extract,
                    &target_for_extract,
                    &root_dir,
                )
            })
            .await
            .map_err(join_error)??;

            Ok(safety_backup)
        }
        .await;

        let mut restarted = false;
        let mut restart_error = None;
        if was_running && stopped {
            self.emit(
                server_id,
                BackupOperation::Restore,
                BackupPhase::Restarting,
                None,
            );
            match self.manager.start_server(server_id).await {
                Ok(()) => restarted = true,
                Err(error) => restart_error = Some(error.to_string()),
            }
        }

        match work_result {
            Ok(safety_backup) => {
                self.emit(
                    server_id,
                    BackupOperation::Restore,
                    BackupPhase::Completed,
                    Some(1.0),
                );
                Ok(RestoreResult {
                    safety_backup,
                    was_running,
                    restarted,
                    restart_error,
                })
            }
            Err(error) => {
                if let Some(restart_error) = restart_error {
                    Err(invalid_input(format!(
                        "{error} The server also failed to restart: {restart_error}"
                    )))
                } else {
                    Err(error)
                }
            }
        }
    }

    pub async fn auto_backup_tick(&self) {
        let now = Utc::now();
        for entry in self.registry.list_servers() {
            let policy = &entry.backup_policy;
            if !policy.enabled {
                continue;
            }
            let snapshots = match list_snapshots(&entry.root_dir) {
                Ok(snapshots) => snapshots,
                Err(error) => {
                    eprintln!("Failed to inspect backups for {}: {error}", entry.name);
                    continue;
                }
            };
            let latest_auto = snapshots
                .iter()
                .find(|snapshot| snapshot.kind == BackupKind::Auto)
                .map(|snapshot| snapshot.created_at);
            let interval = ChronoDuration::hours(i64::from(policy.interval_hours.max(1)));
            let due = latest_auto.is_none_or(|last| now - last >= interval);
            if !due {
                continue;
            }

            let Some(_guard) = self.gate.try_acquire(&entry.id) else {
                continue;
            };
            let status = self.manager.status(&entry.id).await;
            if matches!(status, ServerStatus::Starting | ServerStatus::Stopping) {
                continue;
            }
            if let Err(error) = self
                .create_backup_locked(&entry.id, BackupKind::Auto, true)
                .await
            {
                eprintln!("Auto-backup failed for {}: {error}", entry.name);
            }
        }
    }
}

pub async fn run_scheduler(service: BackupService) {
    let mut interval = tokio::time::interval(SCHEDULER_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        service.auto_backup_tick().await;
    }
}

struct SaveOnGuard {
    manager: ProcessManager,
    server_id: String,
    armed: bool,
}

impl SaveOnGuard {
    fn new(manager: ProcessManager, server_id: String) -> Self {
        Self {
            manager,
            server_id,
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for SaveOnGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let manager = self.manager.clone();
        let server_id = self.server_id.clone();
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                handle.spawn(async move {
                    let _ = manager.send_command(&server_id, "save-on").await;
                });
            }
            Err(_) => {
                eprintln!(
                    "Could not send save-on to {server_id}: no async runtime available during guard drop"
                );
            }
        }
    }
}

async fn wait_for_saved_line(
    server_id: &str,
    events: &mut broadcast::Receiver<ServerEvent>,
    timeout: Duration,
) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let Some(remaining) = deadline.checked_duration_since(tokio::time::Instant::now()) else {
            return false;
        };
        match tokio::time::timeout(remaining, events.recv()).await {
            Err(_) => return false,
            Ok(Ok(ServerEvent::Console(console))) if console.server_id == server_id => {
                if console.lines.iter().any(|line| {
                    line.message.contains("Saved the game")
                        || line.message.contains("Saved the world")
                }) {
                    return true;
                }
            }
            Ok(Ok(ServerEvent::Status(status)))
                if status.server_id == server_id
                    && matches!(
                        status.status,
                        ServerStatus::Stopping | ServerStatus::Stopped | ServerStatus::Crashed
                    ) =>
            {
                return false;
            }
            Ok(Ok(_)) => {}
            Ok(Err(broadcast::error::RecvError::Lagged(_))) => {}
            Ok(Err(broadcast::error::RecvError::Closed)) => return false,
        }
    }
}

fn create_snapshot_with_level(
    root: &Path,
    kind: BackupKind,
    forced_level: Option<&str>,
) -> Result<BackupSnapshot, BeebError> {
    let level_name = match forced_level {
        Some(level) => level.to_string(),
        None => get_simple_properties(&root.join("server.properties"))?.level_name,
    };
    validate_level_name(&level_name).map_err(invalid_input)?;
    let worlds = locate_world_folders(root, &level_name)?;
    if worlds.is_empty() {
        return Err(invalid_input(format!(
            "No world folders found for level-name '{level_name}' in {}.",
            root.display()
        )));
    }

    let backups_dir = root.join(BACKUPS_DIR);
    fs::create_dir_all(&backups_dir).map_err(|error| BeebError::Io {
        message: format!("Failed to create {}: {error}", backups_dir.display()),
    })?;
    let items = collect_world_items(&worlds)?;
    let created_at = Utc::now();
    let (archive_path, file_name) = unique_archive_path(&backups_dir, kind, created_at);
    let temp_path = backups_dir.join(format!(".{file_name}.{}.tmp", Uuid::new_v4()));

    let write_result = write_tar_gz(&temp_path, &items);
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }
    if let Err(error) = fs::rename(&temp_path, &archive_path) {
        let _ = fs::remove_file(&temp_path);
        return Err(BeebError::Io {
            message: format!("Failed to finalize {}: {error}", archive_path.display()),
        });
    }

    let manifest = BackupManifest {
        version: 1,
        kind,
        created_at,
        level_name,
        folders: worlds.iter().map(|(name, _)| name.clone()).collect(),
    };
    if let Err(error) = write_json_atomic(&sidecar_path(&archive_path), &manifest) {
        let _ = fs::remove_file(&archive_path);
        return Err(error);
    }

    let size_bytes = fs::metadata(&archive_path)
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    Ok(BackupSnapshot {
        file_name,
        kind,
        created_at,
        size_bytes,
        level_name: manifest.level_name,
        folders: manifest.folders,
    })
}

fn locate_world_folders(
    root: &Path,
    level_name: &str,
) -> Result<Vec<(String, PathBuf)>, BeebError> {
    let mut worlds = Vec::new();
    for suffix in WORLD_SUFFIXES {
        let name = format!("{level_name}{suffix}");
        let path = root.join(&name);
        match fs::symlink_metadata(&path) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(invalid_input(format!(
                        "World folder {} is a symbolic link; symbolic-link worlds are not supported.",
                        path.display()
                    )));
                }
                if metadata.is_dir() {
                    worlds.push((name, path));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(BeebError::Io {
                    message: format!("Failed to inspect {}: {error}", path.display()),
                });
            }
        }
    }
    Ok(worlds)
}

fn collect_world_items(worlds: &[(String, PathBuf)]) -> Result<Vec<ArchiveItem>, BeebError> {
    let mut items = Vec::new();
    for (folder_name, folder_path) in worlds {
        for entry in WalkDir::new(folder_path)
            .follow_links(false)
            .sort_by_file_name()
        {
            let entry = entry.map_err(|error| BeebError::Io {
                message: format!("Failed to walk {}: {error}", folder_path.display()),
            })?;
            let path = entry.path().to_path_buf();
            let metadata = fs::symlink_metadata(&path).map_err(|error| BeebError::Io {
                message: format!("Failed to inspect {}: {error}", path.display()),
            })?;
            let file_type = metadata.file_type();
            if file_type.is_symlink() || !(file_type.is_file() || file_type.is_dir()) {
                return Err(invalid_input(format!(
                    "Cannot back up {}: symbolic links and special files are not supported.",
                    path.display()
                )));
            }
            let relative = path
                .strip_prefix(folder_path)
                .map_err(|_| invalid_input("Invalid world path."))?;
            let archive_path = if relative.as_os_str().is_empty() {
                PathBuf::from(folder_name)
            } else {
                Path::new(folder_name).join(relative)
            };
            items.push(ArchiveItem {
                path,
                archive_path,
                is_dir: file_type.is_dir(),
            });
        }
    }
    Ok(items)
}

fn write_tar_gz(path: &Path, items: &[ArchiveItem]) -> Result<(), BeebError> {
    let file = File::create(path).map_err(|error| BeebError::Io {
        message: format!("Failed to create {}: {error}", path.display()),
    })?;
    let encoder = GzEncoder::new(file, Compression::default());
    let mut builder = Builder::new(encoder);
    for item in items {
        let result = if item.is_dir {
            builder.append_dir(&item.archive_path, &item.path)
        } else {
            builder.append_path_with_name(&item.path, &item.archive_path)
        };
        result.map_err(|error| BeebError::Io {
            message: format!("Failed to archive {}: {error}", item.path.display()),
        })?;
    }
    let encoder = builder.into_inner().map_err(|error| BeebError::Io {
        message: format!("Failed to finish archive {}: {error}", path.display()),
    })?;
    let file = encoder.finish().map_err(|error| BeebError::Io {
        message: format!("Failed to compress archive {}: {error}", path.display()),
    })?;
    file.sync_all().map_err(|error| BeebError::Io {
        message: format!("Failed to sync archive {}: {error}", path.display()),
    })
}

fn unique_archive_path(
    backups_dir: &Path,
    kind: BackupKind,
    created_at: DateTime<Utc>,
) -> (PathBuf, String) {
    let prefix = match kind {
        BackupKind::Auto => "auto",
        BackupKind::Manual => "manual",
        BackupKind::PreRestore => "pre-restore",
    };
    let stamp = created_at.format("%Y%m%d-%H%M%S");
    for attempt in 0..1000 {
        let suffix = if attempt == 0 {
            String::new()
        } else {
            format!("-{attempt}")
        };
        let file_name = format!("{prefix}-{stamp}{suffix}{ARCHIVE_SUFFIX}");
        let archive = backups_dir.join(&file_name);
        let sidecar = sidecar_path(&archive);
        if !archive.exists() && !sidecar.exists() {
            return (archive, file_name);
        }
    }
    let file_name = format!("{prefix}-{stamp}-{}{ARCHIVE_SUFFIX}", Uuid::new_v4());
    (backups_dir.join(&file_name), file_name)
}

fn sidecar_path(archive_path: &Path) -> PathBuf {
    let file_name = archive_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("backup.tar.gz");
    archive_path.with_file_name(format!("{file_name}.json"))
}

fn read_manifest(archive_path: &Path) -> Result<Option<BackupManifest>, BeebError> {
    let path = sidecar_path(archive_path);
    match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|error| BeebError::Json {
                message: format!("{}: {error}", path.display()),
            }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(BeebError::Io {
            message: format!("Failed to read {}: {error}", path.display()),
        }),
    }
}

fn list_snapshots(root: &Path) -> Result<Vec<BackupSnapshot>, BeebError> {
    let backups_dir = root.join(BACKUPS_DIR);
    if !backups_dir.is_dir() {
        return Ok(Vec::new());
    }
    let read_dir = fs::read_dir(&backups_dir).map_err(|error| BeebError::Io {
        message: format!("Failed to read {}: {error}", backups_dir.display()),
    })?;
    let mut snapshots = Vec::new();
    for item in read_dir {
        let item = item.map_err(|error| BeebError::Io {
            message: format!("Failed to read {}: {error}", backups_dir.display()),
        })?;
        let path = item.path();
        let Some(file_name) = item.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if file_name.starts_with('.') || !file_name.ends_with(ARCHIVE_SUFFIX) || !path.is_file() {
            continue;
        }
        let metadata = match item.metadata() {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        let manifest = read_manifest(&path).ok().flatten();
        let (kind, created_at, level_name, folders) = match manifest {
            Some(manifest) => (
                manifest.kind,
                manifest.created_at,
                manifest.level_name,
                manifest.folders,
            ),
            None => (
                kind_from_file_name(&file_name),
                metadata
                    .modified()
                    .map(DateTime::<Utc>::from)
                    .unwrap_or_else(|_| DateTime::<Utc>::from(SystemTime::UNIX_EPOCH)),
                String::new(),
                Vec::new(),
            ),
        };
        snapshots.push(BackupSnapshot {
            file_name,
            kind,
            created_at,
            size_bytes: metadata.len(),
            level_name,
            folders,
        });
    }
    snapshots.sort_by(|left, right| {
        right
            .created_at
            .cmp(&left.created_at)
            .then_with(|| right.file_name.cmp(&left.file_name))
    });
    Ok(snapshots)
}

fn kind_from_file_name(file_name: &str) -> BackupKind {
    if file_name.starts_with("auto-") {
        BackupKind::Auto
    } else if file_name.starts_with("pre-restore-") {
        BackupKind::PreRestore
    } else {
        BackupKind::Manual
    }
}

fn prune_auto_snapshots(root: &Path, keep: u32) -> Result<(), BeebError> {
    let backups_dir = root.join(BACKUPS_DIR);
    let auto: Vec<BackupSnapshot> = list_snapshots(root)?
        .into_iter()
        .filter(|snapshot| snapshot.kind == BackupKind::Auto)
        .collect();
    for snapshot in auto.into_iter().skip(keep as usize) {
        if let Err(error) = remove_snapshot_files(&backups_dir, &snapshot.file_name) {
            eprintln!(
                "Failed to prune old auto backup {}: {error}",
                snapshot.file_name
            );
        }
    }
    Ok(())
}

fn remove_snapshot_files(backups_dir: &Path, file_name: &str) -> Result<(), BeebError> {
    let archive = backups_dir.join(file_name);
    match fs::remove_file(&archive) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(BeebError::Io {
                message: format!("Failed to delete {}: {error}", archive.display()),
            });
        }
    }
    let sidecar = sidecar_path(&archive);
    match fs::remove_file(&sidecar) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(BeebError::Io {
                message: format!("Failed to delete {}: {error}", sidecar.display()),
            });
        }
    }
    Ok(())
}

fn preflight_archive(archive_path: &Path, manifest: &BackupManifest) -> Result<(), BeebError> {
    let file = File::open(archive_path).map_err(|error| BeebError::Io {
        message: format!("Failed to open {}: {error}", archive_path.display()),
    })?;
    let decoder = GzDecoder::new(file);
    let mut archive = Archive::new(decoder);
    let entries = archive.entries().map_err(|error| {
        invalid_archive(archive_path, &format!("Could not read archive: {error}"))
    })?;
    let mut seen_top = HashSet::new();
    for entry in entries {
        let entry = entry.map_err(|error| {
            invalid_archive(
                archive_path,
                &format!("Could not read archive entry: {error}"),
            )
        })?;
        let (components, _) = validate_archive_entry(archive_path, &entry)?;
        let top = &components[0];
        if !manifest.folders.iter().any(|folder| folder == top) {
            return Err(invalid_archive(
                archive_path,
                &format!("Unexpected top-level folder '{top}'."),
            ));
        }
        seen_top.insert(top.clone());
    }
    let expected: HashSet<String> = manifest.folders.iter().cloned().collect();
    if seen_top.is_empty() {
        return Err(invalid_archive(
            archive_path,
            "Archive contains no world folders.",
        ));
    }
    if seen_top != expected {
        return Err(invalid_archive(
            archive_path,
            "Archive folders do not match its metadata.",
        ));
    }
    Ok(())
}

fn validate_archive_entry(
    archive_path: &Path,
    entry: &tar::Entry<'_, GzDecoder<File>>,
) -> Result<(Vec<String>, bool), BeebError> {
    let entry_type = entry.header().entry_type();
    let is_dir = match entry_type {
        EntryType::Regular => false,
        EntryType::Directory => true,
        _ => {
            return Err(invalid_archive(
                archive_path,
                "Archive contains a symbolic link, hard link, or unsupported entry type.",
            ));
        }
    };
    let raw_bytes = entry.path_bytes();
    let raw = std::str::from_utf8(&raw_bytes)
        .map_err(|_| invalid_archive(archive_path, "Archive entry path is not valid UTF-8."))?;
    let components =
        safe_archive_components(raw).map_err(|reason| invalid_archive(archive_path, &reason))?;
    Ok((components, is_dir))
}

fn safe_archive_components(raw: &str) -> Result<Vec<String>, String> {
    if raw.starts_with('/') || raw.starts_with('\\') {
        return Err("Archive entry uses an absolute path.".to_string());
    }
    let trimmed = raw.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return Err("Archive entry has an empty path.".to_string());
    }
    let mut components = Vec::new();
    for component in trimmed.split(['/', '\\']) {
        if component.is_empty() || component == "." || component == ".." {
            return Err("Archive entry contains an unsafe path component.".to_string());
        }
        if component.contains('\0') || component.contains(':') {
            return Err("Archive entry contains an unsafe path component.".to_string());
        }
        components.push(component.to_string());
    }
    if components.is_empty() {
        return Err("Archive entry has an empty path.".to_string());
    }
    Ok(components)
}

fn map_folder_name(folder: &str, source_level: &str, target_level: &str) -> Option<String> {
    if folder == source_level {
        return Some(target_level.to_string());
    }
    for suffix in ["_nether", "_the_end"] {
        let source = format!("{source_level}{suffix}");
        if folder == source {
            return Some(format!("{target_level}{suffix}"));
        }
    }
    None
}

fn extract_and_swap(
    archive_path: &Path,
    manifest: &BackupManifest,
    target_level: &str,
    root: &Path,
) -> Result<(), BeebError> {
    let staging = root.join(format!(".beeb-restore-{}", Uuid::new_v4()));
    let result = (|| -> Result<(), BeebError> {
        fs::create_dir_all(&staging).map_err(|error| BeebError::Io {
            message: format!("Failed to create {}: {error}", staging.display()),
        })?;
        extract_archive(archive_path, manifest, target_level, &staging)?;
        swap_world_folders(root, target_level, &staging)
    })();
    let _ = fs::remove_dir_all(&staging);
    result
}

fn extract_archive(
    archive_path: &Path,
    manifest: &BackupManifest,
    target_level: &str,
    staging: &Path,
) -> Result<(), BeebError> {
    let file = File::open(archive_path).map_err(|error| BeebError::Io {
        message: format!("Failed to open {}: {error}", archive_path.display()),
    })?;
    let decoder = GzDecoder::new(file);
    let mut archive = Archive::new(decoder);
    let entries = archive.entries().map_err(|error| {
        invalid_archive(archive_path, &format!("Could not read archive: {error}"))
    })?;
    for entry in entries {
        let mut entry = entry.map_err(|error| {
            invalid_archive(
                archive_path,
                &format!("Could not read archive entry: {error}"),
            )
        })?;
        let (components, is_dir) = validate_archive_entry(archive_path, &entry)?;
        let top = &components[0];
        if !manifest.folders.iter().any(|folder| folder == top) {
            return Err(invalid_archive(
                archive_path,
                &format!("Unexpected top-level folder '{top}'."),
            ));
        }
        let mapped_top = map_folder_name(top, &manifest.level_name, target_level)
            .ok_or_else(|| invalid_archive(archive_path, "Unexpected world folder in archive."))?;
        let mut destination = staging.join(mapped_top);
        for component in &components[1..] {
            destination.push(component);
        }
        if is_dir {
            fs::create_dir_all(&destination).map_err(|error| BeebError::Io {
                message: format!("Failed to create {}: {error}", destination.display()),
            })?;
        } else {
            if let Some(parent) = destination.parent() {
                fs::create_dir_all(parent).map_err(|error| BeebError::Io {
                    message: format!("Failed to create {}: {error}", parent.display()),
                })?;
            }
            entry.unpack(&destination).map_err(|error| BeebError::Io {
                message: format!("Failed to extract {}: {error}", destination.display()),
            })?;
        }
    }
    Ok(())
}

fn swap_world_folders(root: &Path, target_level: &str, staging: &Path) -> Result<(), BeebError> {
    let rollback_dir = root.join(format!(".beeb-restore-old-{}", Uuid::new_v4()));
    let mut existing = Vec::new();
    for suffix in WORLD_SUFFIXES {
        let name = format!("{target_level}{suffix}");
        let path = root.join(&name);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
                existing.push(name)
            }
            Ok(_) => {
                return Err(invalid_input(format!(
                    "{} exists but is not a normal folder.",
                    path.display()
                )));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(BeebError::Io {
                    message: format!("Failed to inspect {}: {error}", path.display()),
                });
            }
        }
    }

    let mut staged_names = Vec::new();
    let read_dir = fs::read_dir(staging).map_err(|error| BeebError::Io {
        message: format!("Failed to read {}: {error}", staging.display()),
    })?;
    for item in read_dir {
        let item = item.map_err(|error| BeebError::Io {
            message: format!("Failed to read {}: {error}", staging.display()),
        })?;
        if item.path().is_dir() {
            if let Some(name) = item.file_name().to_str() {
                staged_names.push(name.to_string());
            }
        }
    }
    if staged_names.is_empty() {
        return Err(invalid_input(
            "The archive did not contain any world folders.",
        ));
    }

    fs::create_dir_all(&rollback_dir).map_err(|error| BeebError::Io {
        message: format!("Failed to create {}: {error}", rollback_dir.display()),
    })?;
    let mut moved_old = Vec::new();
    for name in &existing {
        if let Err(error) = fs::rename(root.join(name), rollback_dir.join(name)) {
            for moved in &moved_old {
                let _ = fs::rename(rollback_dir.join(moved), root.join(moved));
            }
            let _ = fs::remove_dir_all(&rollback_dir);
            return Err(BeebError::Io {
                message: format!("Failed to move existing world folder {name}: {error}"),
            });
        }
        moved_old.push(name.clone());
    }

    let mut moved_new = Vec::new();
    for name in &staged_names {
        if let Err(error) = fs::rename(staging.join(name), root.join(name)) {
            for moved in &moved_new {
                let _ = fs::remove_dir_all(root.join(moved));
            }
            for old in &moved_old {
                let _ = fs::rename(rollback_dir.join(old), root.join(old));
            }
            let _ = fs::remove_dir_all(&rollback_dir);
            return Err(BeebError::Io {
                message: format!("Failed to install restored world folder {name}: {error}"),
            });
        }
        moved_new.push(name.clone());
    }
    if let Err(error) = fs::remove_dir_all(&rollback_dir) {
        eprintln!(
            "Restored world, but could not remove old-world staging folder {}: {error}",
            rollback_dir.display()
        );
    }
    Ok(())
}

fn validate_archive_file_name(file_name: &str) -> Result<(), BeebError> {
    if file_name.is_empty()
        || file_name == "."
        || file_name == ".."
        || file_name.contains(['/', '\\', '\0'])
        || !file_name.ends_with(ARCHIVE_SUFFIX)
        || Path::new(file_name)
            .file_name()
            .and_then(|name| name.to_str())
            != Some(file_name)
    {
        return Err(invalid_input("Invalid backup file name."));
    }
    Ok(())
}

fn invalid_archive(archive_path: &Path, message: &str) -> BeebError {
    BeebError::InvalidArchive {
        path: archive_path.display().to_string(),
        message: message.to_string(),
    }
}

fn join_error(error: JoinError) -> BeebError {
    BeebError::Io {
        message: format!("Background task failed: {error}"),
    }
}

fn invalid_input(message: impl Into<String>) -> BeebError {
    BeebError::InvalidInput {
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{LaunchTarget, ServerEntry, ServerLoader};
    use crate::services::TempDir;

    fn test_entry(temp: &TempDir) -> ServerEntry {
        let root = temp.path().join("server");
        fs::create_dir_all(&root).unwrap();
        ServerEntry::new(
            "Test",
            &root,
            LaunchTarget::Jar {
                jar_path: root.join("server.jar"),
            },
            ServerLoader::Vanilla,
            Some("1.20.4".to_string()),
        )
    }

    fn write_world(root: &Path, name: &str, files: &[(&str, &str)]) {
        fs::create_dir_all(root.join(name)).unwrap();
        for (relative, content) in files {
            let path = root.join(name).join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, content).unwrap();
        }
    }

    fn archive_names(path: &Path) -> Vec<String> {
        let file = File::open(path).unwrap();
        let mut archive = Archive::new(GzDecoder::new(file));
        let mut names = Vec::new();
        for entry in archive.entries().unwrap() {
            let entry = entry.unwrap();
            names.push(entry.path().unwrap().to_string_lossy().replace('\\', "/"));
        }
        names
    }

    #[test]
    fn creates_world_only_archive_with_siblings_and_sidecar() {
        let temp = TempDir::new();
        let entry = test_entry(&temp);
        write_world(
            &entry.root_dir,
            "world",
            &[("level.dat", "overworld"), ("DIM-1/data.bin", "nether")],
        );
        write_world(
            &entry.root_dir,
            "world_nether",
            &[("data.bin", "bukkit nether")],
        );
        write_world(&entry.root_dir, "world_the_end", &[("data.bin", "end")]);
        fs::create_dir_all(entry.root_dir.join("logs")).unwrap();
        fs::write(entry.root_dir.join("logs/latest.log"), "not a world").unwrap();

        let snapshot =
            create_snapshot_with_level(&entry.root_dir, BackupKind::Manual, None).unwrap();
        assert_eq!(snapshot.kind, BackupKind::Manual);
        assert_eq!(snapshot.level_name, "world");
        assert_eq!(
            snapshot.folders,
            vec!["world", "world_nether", "world_the_end"]
        );
        let archive_path = entry.root_dir.join("backups").join(&snapshot.file_name);
        let names = archive_names(&archive_path);
        assert!(names.iter().any(|name| name == "world/level.dat"));
        assert!(names.iter().any(|name| name == "world/DIM-1/data.bin"));
        assert!(names.iter().any(|name| name == "world_nether/data.bin"));
        assert!(names.iter().any(|name| name == "world_the_end/data.bin"));
        assert!(!names.iter().any(|name| name.contains("logs")));
        assert!(sidecar_path(&archive_path).is_file());

        let listed = list_snapshots(&entry.root_dir).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].file_name, snapshot.file_name);
    }

    #[test]
    fn retention_prunes_only_old_auto_snapshots() {
        let temp = TempDir::new();
        let entry = test_entry(&temp);
        write_world(&entry.root_dir, "world", &[("level.dat", "data")]);
        let backups = entry.root_dir.join("backups");
        fs::create_dir_all(&backups).unwrap();
        for prefix in ["auto", "auto", "auto", "manual", "pre-restore"] {
            let path = backups.join(format!("{prefix}-{}.tar.gz", Uuid::new_v4()));
            fs::write(&path, b"x").unwrap();
            let kind = if prefix == "auto" {
                BackupKind::Auto
            } else if prefix == "manual" {
                BackupKind::Manual
            } else {
                BackupKind::PreRestore
            };
            write_json_atomic(
                &sidecar_path(&path),
                &BackupManifest {
                    version: 1,
                    kind,
                    created_at: Utc::now(),
                    level_name: "world".to_string(),
                    folders: vec!["world".to_string()],
                },
            )
            .unwrap();
        }
        prune_auto_snapshots(&entry.root_dir, 1).unwrap();
        let remaining = list_snapshots(&entry.root_dir).unwrap();
        assert_eq!(
            remaining
                .iter()
                .filter(|s| s.kind == BackupKind::Auto)
                .count(),
            1
        );
        assert_eq!(
            remaining
                .iter()
                .filter(|s| s.kind == BackupKind::Manual)
                .count(),
            1
        );
        assert_eq!(
            remaining
                .iter()
                .filter(|s| s.kind == BackupKind::PreRestore)
                .count(),
            1
        );
    }

    #[test]
    fn rejects_traversal_links_and_absolute_entries() {
        let temp = TempDir::new();
        let root = temp.path();
        let archive_path = root.join("bad.tar.gz");

        let write_entry = |name: &str, entry_type: EntryType| {
            let file = File::create(&archive_path).unwrap();
            let encoder = GzEncoder::new(file, Compression::default());
            let mut builder = Builder::new(encoder);
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(entry_type);
            header.set_mode(0o644);
            header.set_mtime(0);
            header.set_size(if entry_type == EntryType::Regular {
                4
            } else {
                0
            });
            if entry_type == EntryType::Symlink {
                header.set_link_name("target").unwrap();
            }
            {
                let gnu = header.as_gnu_mut().unwrap();
                gnu.name.fill(0);
                let bytes = name.as_bytes();
                gnu.name[..bytes.len()].copy_from_slice(bytes);
            }
            header.set_cksum();
            if entry_type == EntryType::Regular {
                builder.append(&header, &b"data"[..]).unwrap();
            } else {
                builder.append(&header, &[][..]).unwrap();
            }
            builder.into_inner().unwrap().finish().unwrap();
        };

        for bad_name in ["../evil", "/absolute", "world/../../evil", "C:\\evil\\file"] {
            write_entry(bad_name, EntryType::Regular);
            let manifest = BackupManifest {
                version: 1,
                kind: BackupKind::Manual,
                created_at: Utc::now(),
                level_name: "world".to_string(),
                folders: vec!["world".to_string(), "../evil".to_string()],
            };
            let result = preflight_archive(&archive_path, &manifest);
            assert!(result.is_err(), "expected rejection for {bad_name}");
        }

        write_entry("world/link", EntryType::Symlink);
        let manifest = BackupManifest {
            version: 1,
            kind: BackupKind::Manual,
            created_at: Utc::now(),
            level_name: "world".to_string(),
            folders: vec!["world".to_string()],
        };
        assert!(matches!(
            preflight_archive(&archive_path, &manifest),
            Err(BeebError::InvalidArchive { .. })
        ));

        assert!(matches!(
            validate_archive_file_name("../escape.tar.gz"),
            Err(BeebError::InvalidInput { .. })
        ));
    }

    #[test]
    fn restore_creates_safety_copy_swaps_worlds_and_remaps_level_name() {
        let temp = TempDir::new();
        let entry = test_entry(&temp);
        write_world(&entry.root_dir, "oldworld", &[("level.dat", "old")]);
        write_world(
            &entry.root_dir,
            "oldworld_nether",
            &[("data.bin", "old nether")],
        );
        let snapshot =
            create_snapshot_with_level(&entry.root_dir, BackupKind::Manual, Some("oldworld"))
                .unwrap();
        let archive_path = entry.root_dir.join("backups").join(&snapshot.file_name);
        let manifest = read_manifest(&archive_path).unwrap().unwrap();

        // The server now uses a different level name and has newer world data.
        fs::remove_dir_all(entry.root_dir.join("oldworld")).unwrap();
        fs::remove_dir_all(entry.root_dir.join("oldworld_nether")).unwrap();
        write_world(&entry.root_dir, "newworld", &[("level.dat", "new")]);
        write_world(
            &entry.root_dir,
            "newworld_the_end",
            &[("data.bin", "stale end")],
        );
        write_world(
            &entry.root_dir,
            "world",
            &[("level.dat", "should be captured")],
        );

        preflight_archive(&archive_path, &manifest).unwrap();
        extract_and_swap(&archive_path, &manifest, "newworld", &entry.root_dir).unwrap();

        assert_eq!(
            fs::read_to_string(entry.root_dir.join("newworld/level.dat")).unwrap(),
            "old"
        );
        assert_eq!(
            fs::read_to_string(entry.root_dir.join("newworld_nether/data.bin")).unwrap(),
            "old nether"
        );
        assert!(!entry.root_dir.join("newworld_the_end").exists());
        assert!(entry.root_dir.join("world/level.dat").exists());
        let leftovers: Vec<_> = fs::read_dir(&entry.root_dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|item| {
                item.file_name()
                    .to_string_lossy()
                    .starts_with(".beeb-restore")
            })
            .collect();
        assert!(leftovers.is_empty());
    }

    fn write_mock_server_script(root: &Path, log_path: &Path) -> PathBuf {
        if cfg!(windows) {
            let log_literal = log_path.display().to_string().replace('\'', "''");
            let mock = root.join("mock.ps1");
            fs::write(
                &mock,
                format!(
                    "[Console]::Out.WriteLine('[12:00:01] [Server thread/INFO]: Done (0.1s)! For help, type \"help\"')\n[Console]::Out.Flush()\nwhile ($true) {{\n  $line = [Console]::In.ReadLine()\n  if ($null -eq $line) {{ break }}\n  [System.IO.File]::AppendAllText('{log_literal}', $line + \"`n\")\n  if ($line -eq 'save-all flush') {{ [Console]::Out.WriteLine('[12:00:02] [Server thread/INFO]: Saved the game'); [Console]::Out.Flush() }}\n  if ($line -eq 'stop') {{ break }}\n}}\n"
                ),
            )
            .unwrap();
            let path = root.join("run.bat");
            fs::write(
                &path,
                "@echo off\r\npowershell.exe -NoProfile -ExecutionPolicy Bypass -File \"%~dp0mock.ps1\"\r\nexit /b %ERRORLEVEL%\r\n",
            )
            .unwrap();
            path
        } else {
            let path = root.join("run.sh");
            fs::write(
                &path,
                format!(
                    "#!/bin/sh\necho '[12:00:01] [Server thread/INFO]: Done (0.1s)! For help, type \"help\"'\nwhile IFS= read -r line; do\n  echo \"$line\" >> '{}'\n  if [ \"$line\" = \"save-all flush\" ]; then echo '[12:00:02] [Server thread/INFO]: Saved the game'; fi\n  if [ \"$line\" = \"stop\" ]; then exit 0; fi\ndone\n",
                    log_path.display()
                ),
            )
            .unwrap();
            path
        }
    }

    fn archive_file_text(archive_path: &Path, wanted: &str) -> Option<String> {
        use std::io::Read;
        let file = File::open(archive_path).ok()?;
        let mut archive = Archive::new(GzDecoder::new(file));
        for entry in archive.entries().ok()? {
            let mut entry = entry.ok()?;
            if entry.path().ok()?.to_string_lossy().replace('\\', "/") == wanted {
                let mut text = String::new();
                entry.read_to_string(&mut text).ok()?;
                return Some(text);
            }
        }
        None
    }

    #[tokio::test]
    async fn hot_backup_saves_off_flushes_archives_and_always_restores_auto_save() {
        let temp = TempDir::new();
        let root = temp.path().join("server");
        fs::create_dir_all(&root).unwrap();
        write_world(&root, "world", &[("level.dat", "data")]);
        fs::write(root.join("eula.txt"), "eula=true\n").unwrap();
        let log_path = temp.path().join("commands.log");
        let script_path = write_mock_server_script(&root, &log_path);
        let registry = Registry::load(temp.path().join("config")).unwrap();
        let entry = registry
            .add_server(ServerEntry::new(
                "Fake",
                &root,
                LaunchTarget::CustomScript { script_path },
                ServerLoader::Custom,
                None,
            ))
            .unwrap();
        let manager = ProcessManager::new(registry.clone());
        let gate = OperationGate::default();
        let service = BackupService::new(registry, manager.clone(), gate);
        manager.start_server(&entry.id).await.unwrap();
        wait_for_status(&manager, &entry.id, ServerStatus::Online).await;

        let snapshot = service.create_backup(&entry.id).await.unwrap();
        assert_eq!(snapshot.kind, BackupKind::Manual);
        manager.stop_server(&entry.id).await.unwrap();
        let commands = fs::read_to_string(&log_path).unwrap();
        let lines: Vec<&str> = commands.lines().collect();
        let save_off = lines.iter().position(|line| *line == "save-off").unwrap();
        let save_all = lines
            .iter()
            .position(|line| *line == "save-all flush")
            .unwrap();
        assert!(save_off < save_all);
        assert!(lines.iter().skip(save_all).any(|line| *line == "save-on"));

        // Break the backup target so archiving fails after save-off; save-on must still be sent.
        fs::rename(root.join("backups"), temp.path().join("backups-ok")).unwrap();
        fs::write(root.join("backups"), b"blocker").unwrap();
        fs::write(&log_path, "").unwrap();
        manager.start_server(&entry.id).await.unwrap();
        wait_for_status(&manager, &entry.id, ServerStatus::Online).await;
        let result = service.create_backup(&entry.id).await;
        assert!(result.is_err());
        manager.stop_server(&entry.id).await.unwrap();
        let commands = fs::read_to_string(&log_path).unwrap();
        let lines: Vec<&str> = commands.lines().collect();
        let save_off = lines.iter().position(|line| *line == "save-off").unwrap();
        let save_all = lines
            .iter()
            .position(|line| *line == "save-all flush")
            .unwrap();
        let save_on = lines.iter().position(|line| *line == "save-on").unwrap();
        assert!(save_off < save_all && save_all < save_on);
    }

    #[tokio::test]
    async fn restore_service_stops_running_server_creates_safety_copy_and_restarts() {
        let temp = TempDir::new();
        let root = temp.path().join("server");
        fs::create_dir_all(&root).unwrap();
        write_world(&root, "world", &[("level.dat", "snapshot")]);
        fs::write(root.join("eula.txt"), "eula=true\n").unwrap();
        let log_path = temp.path().join("commands.log");
        let script_path = write_mock_server_script(&root, &log_path);
        let registry = Registry::load(temp.path().join("config")).unwrap();
        let entry = registry
            .add_server(ServerEntry::new(
                "Fake",
                &root,
                LaunchTarget::CustomScript { script_path },
                ServerLoader::Custom,
                None,
            ))
            .unwrap();
        let manager = ProcessManager::new(registry.clone());
        let gate = OperationGate::default();
        let service = BackupService::new(registry, manager.clone(), gate);
        manager.start_server(&entry.id).await.unwrap();
        wait_for_status(&manager, &entry.id, ServerStatus::Online).await;

        let snapshot = service.create_backup(&entry.id).await.unwrap();
        fs::write(root.join("world/level.dat"), "newer").unwrap();

        let result = service
            .restore_backup(&entry.id, &snapshot.file_name)
            .await
            .unwrap();
        assert!(result.was_running);
        assert!(result.restarted);
        assert!(result.restart_error.is_none());
        let safety = result
            .safety_backup
            .expect("running restore creates safety copy");
        assert!(safety.starts_with("pre-restore-"));
        assert_eq!(
            fs::read_to_string(root.join("world/level.dat")).unwrap(),
            "snapshot"
        );
        wait_for_status(&manager, &entry.id, ServerStatus::Online).await;
        let safety_archive = root.join("backups").join(&safety);
        assert_eq!(
            archive_file_text(&safety_archive, "world/level.dat").as_deref(),
            Some("newer")
        );
        let snapshots = service.list_backups(&entry.id).unwrap();
        assert!(snapshots
            .iter()
            .any(|item| item.file_name == safety && item.kind == BackupKind::PreRestore));
        manager.stop_server(&entry.id).await.unwrap();
    }

    #[tokio::test]
    async fn auto_backup_tick_creates_baseline_and_skips_busy_servers() {
        let temp = TempDir::new();
        let registry = Registry::load(temp.path().join("config")).unwrap();
        let entry = registry.add_server(test_entry(&temp)).unwrap();
        write_world(&entry.root_dir, "world", &[("level.dat", "data")]);
        let manager = ProcessManager::new(registry.clone());
        let gate = OperationGate::default();
        let service = BackupService::new(registry, manager, gate.clone());

        let guard = gate.try_acquire(&entry.id).unwrap();
        service.auto_backup_tick().await;
        assert!(service.list_backups(&entry.id).unwrap().is_empty());
        drop(guard);

        service.auto_backup_tick().await;
        let snapshots = service.list_backups(&entry.id).unwrap();
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].kind, BackupKind::Auto);

        service.auto_backup_tick().await;
        assert_eq!(service.list_backups(&entry.id).unwrap().len(), 1);
    }

    async fn wait_for_status(manager: &ProcessManager, server_id: &str, expected: ServerStatus) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while manager.status(server_id).await != expected {
            assert!(
                std::time::Instant::now() < deadline,
                "server did not reach {expected:?}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}
