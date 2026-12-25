use crate::models::{AppSettings, BeebError, ServerEntry};
use crate::services::{
    canonical_display_path, is_same_or_descendant, normalize_display_path, path_key,
};
use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};
use uuid::Uuid;

const SERVERS_FILE: &str = "servers.json";
const SETTINGS_FILE: &str = "settings.json";

#[derive(Debug, Clone, Default)]
struct RegistryData {
    servers: Vec<ServerEntry>,
    settings: AppSettings,
}

#[derive(Debug, Clone)]
pub struct Registry {
    config_dir: PathBuf,
    data: Arc<RwLock<RegistryData>>,
}

impl Registry {
    pub fn load(config_dir: impl Into<PathBuf>) -> Result<Self, BeebError> {
        let config_dir = config_dir.into();
        let servers: Vec<ServerEntry> = read_json_or_default(&config_dir.join(SERVERS_FILE))?;
        let settings: AppSettings = read_json_or_default(&config_dir.join(SETTINGS_FILE))?;
        Ok(Self {
            config_dir,
            data: Arc::new(RwLock::new(RegistryData { servers, settings })),
        })
    }

    pub fn list_servers(&self) -> Vec<ServerEntry> {
        self.read_data().servers.clone()
    }

    pub fn get_server(&self, id: &str) -> Result<ServerEntry, BeebError> {
        self.read_data()
            .servers
            .iter()
            .find(|server| server.id == id)
            .cloned()
            .ok_or_else(|| BeebError::ServerNotFound { id: id.to_string() })
    }

    pub fn add_server(&self, mut entry: ServerEntry) -> Result<ServerEntry, BeebError> {
        validate_entry(&entry)?;
        entry.root_dir = resolve_root_dir(&entry.root_dir)?;
        entry.id = Uuid::new_v4().to_string();
        entry.last_started_at = None;
        entry.last_stopped_at = None;

        let mut data = self.write_data();
        if data
            .servers
            .iter()
            .any(|server| path_key(&server.root_dir) == path_key(&entry.root_dir))
        {
            return Err(BeebError::ServerAlreadyRegistered {
                root_dir: entry.root_dir.display().to_string(),
            });
        }

        let mut next_servers = data.servers.clone();
        next_servers.push(entry.clone());
        write_json_atomic(&self.config_dir, SERVERS_FILE, &next_servers)?;
        data.servers = next_servers;
        Ok(entry)
    }

    pub fn update_server(&self, mut entry: ServerEntry) -> Result<ServerEntry, BeebError> {
        validate_entry(&entry)?;
        entry.root_dir = resolve_root_dir(&entry.root_dir)?;

        let mut data = self.write_data();
        let Some(index) = data.servers.iter().position(|server| server.id == entry.id) else {
            return Err(BeebError::ServerNotFound { id: entry.id });
        };
        if data
            .servers
            .iter()
            .enumerate()
            .any(|(other_index, server)| {
                other_index != index && path_key(&server.root_dir) == path_key(&entry.root_dir)
            })
        {
            return Err(BeebError::ServerAlreadyRegistered {
                root_dir: entry.root_dir.display().to_string(),
            });
        }

        let mut next_servers = data.servers.clone();
        next_servers[index] = entry.clone();
        write_json_atomic(&self.config_dir, SERVERS_FILE, &next_servers)?;
        data.servers = next_servers;
        Ok(entry)
    }

    pub fn reorder_servers(&self, ids: &[String]) -> Result<Vec<ServerEntry>, BeebError> {
        let mut data = self.write_data();
        if ids.len() != data.servers.len() {
            return Err(invalid_input(
                "Reorder must include every registered server exactly once.",
            ));
        }
        let mut by_id: HashMap<String, ServerEntry> = data
            .servers
            .iter()
            .cloned()
            .map(|server| (server.id.clone(), server))
            .collect();
        let mut next_servers = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(server) = by_id.remove(id) else {
                return Err(invalid_input(
                    "Reorder must include every registered server exactly once.",
                ));
            };
            next_servers.push(server);
        }
        write_json_atomic(&self.config_dir, SERVERS_FILE, &next_servers)?;
        data.servers = next_servers.clone();
        Ok(next_servers)
    }

    pub fn record_started(&self, id: &str, at: DateTime<Utc>) -> Result<(), BeebError> {
        self.update_timestamp(id, |entry| entry.last_started_at = Some(at))
    }

    pub fn record_stopped(&self, id: &str, at: DateTime<Utc>) -> Result<(), BeebError> {
        self.update_timestamp(id, |entry| entry.last_stopped_at = Some(at))
    }

    fn update_timestamp(
        &self,
        id: &str,
        update: impl FnOnce(&mut ServerEntry),
    ) -> Result<(), BeebError> {
        let mut data = self.write_data();
        let Some(index) = data.servers.iter().position(|server| server.id == id) else {
            return Err(BeebError::ServerNotFound { id: id.to_string() });
        };
        let mut next_servers = data.servers.clone();
        update(&mut next_servers[index]);
        write_json_atomic(&self.config_dir, SERVERS_FILE, &next_servers)?;
        data.servers = next_servers;
        Ok(())
    }

    pub fn get_settings(&self) -> AppSettings {
        self.read_data().settings.clone()
    }

    pub fn save_settings(&self, settings: AppSettings) -> Result<AppSettings, BeebError> {
        let mut data = self.write_data();
        write_json_atomic(&self.config_dir, SETTINGS_FILE, &settings)?;
        data.settings = settings.clone();
        Ok(settings)
    }

    pub fn remove_server(
        &self,
        id: &str,
        delete_files: bool,
        is_running: impl FnOnce(&str) -> bool,
    ) -> Result<(), BeebError> {
        let snapshot = self.get_server(id)?;
        if is_running(&snapshot.id) {
            return Err(BeebError::ServerRunning { id: snapshot.id });
        }
        if delete_files {
            validate_delete_target(&snapshot.root_dir, &self.config_dir)?;
        }

        let mut data = self.write_data();
        let Some(index) = data.servers.iter().position(|server| server.id == id) else {
            return Err(BeebError::ServerNotFound { id: id.to_string() });
        };
        let server = data.servers[index].clone();
        let delete_target = if delete_files {
            Some(validate_delete_target(&server.root_dir, &self.config_dir)?)
        } else {
            None
        };
        let mut next_servers = data.servers.clone();
        next_servers.remove(index);
        write_json_atomic(&self.config_dir, SERVERS_FILE, &next_servers)?;
        data.servers = next_servers;
        drop(data);

        if let Some(target) = delete_target {
            if let Err(error) = fs::remove_dir_all(&target) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    return Err(BeebError::DeleteFilesFailed {
                        id: id.to_string(),
                        path: target.display().to_string(),
                        message: error.to_string(),
                    });
                }
            }
        }
        Ok(())
    }

    fn read_data(&self) -> RwLockReadGuard<'_, RegistryData> {
        self.data
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn write_data(&self) -> RwLockWriteGuard<'_, RegistryData> {
        self.data
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn validate_entry(entry: &ServerEntry) -> Result<(), BeebError> {
    if entry.name.trim().is_empty() {
        return Err(invalid_input("Server name cannot be empty."));
    }
    if entry.memory_gb == 0 {
        return Err(invalid_input("Memory must be at least 1 GB."));
    }
    if entry.backup_policy.interval_hours == 0 {
        return Err(invalid_input("Backup interval must be at least 1 hour."));
    }
    if entry.backup_policy.retention_count == 0 {
        return Err(invalid_input(
            "Backup retention must keep at least 1 snapshot.",
        ));
    }
    Ok(())
}

fn resolve_root_dir(path: &Path) -> Result<PathBuf, BeebError> {
    if path.as_os_str().is_empty() {
        return Err(invalid_input("Server root directory cannot be empty."));
    }
    if !path.exists() {
        return Err(BeebError::PathNotFound {
            path: path.display().to_string(),
        });
    }
    if !path.is_dir() {
        return Err(invalid_input(format!(
            "Server root is not a directory: {}",
            path.display()
        )));
    }
    canonical_display_path(path).map_err(|error| BeebError::Io {
        message: format!("Failed to resolve {}: {error}", path.display()),
    })
}

fn validate_delete_target(root: &Path, config_dir: &Path) -> Result<PathBuf, BeebError> {
    validate_delete_target_against(root, config_dir, dirs::home_dir().as_deref())
}

fn validate_delete_target_against(
    root: &Path,
    config_dir: &Path,
    home: Option<&Path>,
) -> Result<PathBuf, BeebError> {
    if root.as_os_str().is_empty() {
        return Err(unsafe_target(root, "path is empty"));
    }
    let target = if root.exists() {
        canonical_display_path(root).map_err(|error| BeebError::Io {
            message: format!("Failed to resolve {}: {error}", root.display()),
        })?
    } else {
        normalize_display_path(root)
    };
    if target.parent().is_none() {
        return Err(unsafe_target(&target, "path is a filesystem root"));
    }
    if let Some(home) = home {
        if is_same_or_descendant(home, &target) {
            return Err(unsafe_target(
                &target,
                "path is the user's home directory or an ancestor of it",
            ));
        }
    }
    if is_same_or_descendant(config_dir, &target) {
        return Err(unsafe_target(
            &target,
            "path contains Beeb's config directory",
        ));
    }
    Ok(target)
}

fn unsafe_target(path: &Path, reason: &str) -> BeebError {
    BeebError::UnsafeDeleteTarget {
        path: path.display().to_string(),
        reason: reason.to_string(),
    }
}

fn invalid_input(message: impl Into<String>) -> BeebError {
    BeebError::InvalidInput {
        message: message.into(),
    }
}

fn read_json_or_default<T>(path: &Path) -> Result<T, BeebError>
where
    T: DeserializeOwned + Default,
{
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| BeebError::Json {
            message: format!("{}: {error}", path.display()),
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(BeebError::Io {
            message: format!("Failed to read {}: {error}", path.display()),
        }),
    }
}

fn write_json_atomic<T: Serialize>(
    config_dir: &Path,
    file_name: &str,
    value: &T,
) -> Result<(), BeebError> {
    fs::create_dir_all(config_dir).map_err(|error| BeebError::Io {
        message: format!("Failed to create {}: {error}", config_dir.display()),
    })?;
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');

    let target = config_dir.join(file_name);
    let temp_path = config_dir.join(format!(".{file_name}.{}.tmp", Uuid::new_v4()));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temp_path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp_path, &target)
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(BeebError::Io {
            message: format!("Failed to write {}: {error}", target.display()),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BackupPolicy, GcPreset, LaunchTarget, ServerLoader, Theme};
    use crate::services::TempDir;

    fn entry(root: &Path, name: &str) -> ServerEntry {
        ServerEntry::new(
            name,
            root,
            LaunchTarget::Jar {
                jar_path: root.join("server.jar"),
            },
            ServerLoader::Paper,
            Some("1.21.1".to_string()),
        )
    }

    fn no_temp_files(dir: &Path) -> bool {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .all(|entry| !entry.file_name().to_string_lossy().ends_with(".tmp"))
    }

    #[test]
    fn load_missing_files_uses_defaults() {
        let temp = TempDir::new();
        let registry = Registry::load(temp.path().join("config")).unwrap();
        assert!(registry.list_servers().is_empty());
        assert_eq!(registry.get_settings(), AppSettings::default());
        assert!(!temp.path().join("config").join(SERVERS_FILE).exists());
    }

    #[test]
    fn add_persists_with_defaults_and_reloads() {
        let temp = TempDir::new();
        let root = temp.path().join("my-server");
        fs::create_dir_all(&root).unwrap();
        let config = temp.path().join("config");

        let registry = Registry::load(&config).unwrap();
        let added = registry.add_server(entry(&root, "My Server")).unwrap();
        assert!(!added.id.is_empty());
        assert_eq!(added.name, "My Server");
        assert_eq!(path_key(&added.root_dir), path_key(&root));
        assert_eq!(added.memory_gb, 2);
        assert_eq!(added.gc_preset, GcPreset::AikarG1GC);
        assert_eq!(added.backup_policy, BackupPolicy::default());
        assert!(!added.rcon_telemetry_enabled);
        assert_eq!(added.last_started_at, None);
        assert_eq!(registry.get_server(&added.id).unwrap(), added);
        assert!(no_temp_files(&config));

        let duplicate = registry.add_server(entry(&root, "Duplicate")).unwrap_err();
        assert!(matches!(
            duplicate,
            BeebError::ServerAlreadyRegistered { .. }
        ));

        let reloaded = Registry::load(&config).unwrap();
        assert_eq!(reloaded.list_servers(), vec![added]);
    }

    #[test]
    fn update_reorder_and_settings_round_trip() {
        let temp = TempDir::new();
        let first_root = temp.path().join("first");
        let second_root = temp.path().join("second");
        fs::create_dir_all(&first_root).unwrap();
        fs::create_dir_all(&second_root).unwrap();
        let config = temp.path().join("config");
        let registry = Registry::load(&config).unwrap();

        let first = registry.add_server(entry(&first_root, "First")).unwrap();
        let second = registry.add_server(entry(&second_root, "Second")).unwrap();

        let mut updated = first.clone();
        updated.name = "First Renamed".to_string();
        updated.memory_gb = 6;
        updated.java_path_override = Some(PathBuf::from("C:/Java/bin/java.exe"));
        updated.backup_policy = BackupPolicy {
            enabled: false,
            interval_hours: 12,
            retention_count: 5,
        };
        let saved = registry.update_server(updated).unwrap();
        assert_eq!(saved.name, "First Renamed");
        assert_eq!(registry.get_server(&first.id).unwrap(), saved);

        let reordered = registry
            .reorder_servers(&[second.id.clone(), first.id.clone()])
            .unwrap();
        assert_eq!(
            reordered
                .iter()
                .map(|server| &server.id)
                .collect::<Vec<_>>(),
            vec![&second.id, &first.id]
        );
        assert!(matches!(
            registry.reorder_servers(&[first.id.clone(), first.id.clone()]),
            Err(BeebError::InvalidInput { .. })
        ));
        assert!(matches!(
            registry.reorder_servers(std::slice::from_ref(&first.id)),
            Err(BeebError::InvalidInput { .. })
        ));
        assert_eq!(
            registry
                .list_servers()
                .iter()
                .map(|server| &server.id)
                .collect::<Vec<_>>(),
            vec![&second.id, &first.id]
        );

        let settings = AppSettings {
            theme: Theme::Dark,
            inspector_collapsed: true,
            minimize_to_tray: false,
        };
        registry.save_settings(settings.clone()).unwrap();
        assert_eq!(registry.get_settings(), settings);

        let reloaded = Registry::load(&config).unwrap();
        assert_eq!(reloaded.list_servers()[0].id, second.id);
        assert_eq!(reloaded.list_servers()[1], saved);
        assert_eq!(reloaded.get_settings(), settings);
        assert!(no_temp_files(&config));
    }

    #[test]
    fn add_rejects_invalid_entries() {
        let temp = TempDir::new();
        let root = temp.path().join("server");
        fs::create_dir_all(&root).unwrap();
        let registry = Registry::load(temp.path().join("config")).unwrap();

        let mut blank_name = entry(&root, "   ");
        assert!(matches!(
            registry.add_server(blank_name.clone()),
            Err(BeebError::InvalidInput { .. })
        ));
        blank_name.name = "Valid".to_string();
        blank_name.memory_gb = 0;
        assert!(matches!(
            registry.add_server(blank_name.clone()),
            Err(BeebError::InvalidInput { .. })
        ));
        blank_name.memory_gb = 2;
        blank_name.backup_policy.interval_hours = 0;
        assert!(matches!(
            registry.add_server(blank_name.clone()),
            Err(BeebError::InvalidInput { .. })
        ));
        blank_name.backup_policy.interval_hours = 6;
        blank_name.backup_policy.retention_count = 0;
        assert!(matches!(
            registry.add_server(blank_name),
            Err(BeebError::InvalidInput { .. })
        ));

        let missing = entry(&temp.path().join("missing"), "Missing");
        assert!(matches!(
            registry.add_server(missing),
            Err(BeebError::PathNotFound { .. })
        ));
        assert!(registry.list_servers().is_empty());
    }

    #[test]
    fn remove_refuses_while_running() {
        let temp = TempDir::new();
        let root = temp.path().join("running");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("marker.txt"), "keep").unwrap();
        let registry = Registry::load(temp.path().join("config")).unwrap();
        let added = registry.add_server(entry(&root, "Running")).unwrap();

        let result = registry.remove_server(&added.id, false, |_| true);
        assert!(matches!(result, Err(BeebError::ServerRunning { .. })));
        assert_eq!(registry.list_servers().len(), 1);
        assert!(root.join("marker.txt").exists());
    }

    #[test]
    fn remove_unlink_only_keeps_files() {
        let temp = TempDir::new();
        let root = temp.path().join("unlink-only");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("marker.txt"), "keep").unwrap();
        let config = temp.path().join("config");
        let registry = Registry::load(&config).unwrap();
        let added = registry.add_server(entry(&root, "Unlink Only")).unwrap();

        registry.remove_server(&added.id, false, |_| false).unwrap();
        assert!(registry.list_servers().is_empty());
        assert!(root.join("marker.txt").exists());
        assert!(Registry::load(&config).unwrap().list_servers().is_empty());
        assert!(matches!(
            registry.get_server(&added.id),
            Err(BeebError::ServerNotFound { .. })
        ));
    }

    #[test]
    fn remove_with_delete_files_unlinks_and_deletes_directory() {
        let temp = TempDir::new();
        let root = temp.path().join("delete-me");
        fs::create_dir_all(root.join("world")).unwrap();
        fs::write(root.join("world").join("level.dat"), "data").unwrap();
        let config = temp.path().join("config");
        let registry = Registry::load(&config).unwrap();
        let added = registry.add_server(entry(&root, "Delete Me")).unwrap();

        registry.remove_server(&added.id, true, |_| false).unwrap();
        assert!(registry.list_servers().is_empty());
        assert!(!root.exists());
        assert!(Registry::load(&config).unwrap().list_servers().is_empty());
    }

    #[test]
    fn remove_accepts_a_root_that_is_already_missing() {
        let temp = TempDir::new();
        let root = temp.path().join("vanished");
        fs::create_dir_all(&root).unwrap();
        let registry = Registry::load(temp.path().join("config")).unwrap();
        let added = registry.add_server(entry(&root, "Vanished")).unwrap();
        fs::remove_dir_all(&root).unwrap();

        registry.remove_server(&added.id, true, |_| false).unwrap();
        assert!(registry.list_servers().is_empty());
    }

    #[test]
    fn delete_target_guard_protects_root_home_and_config_ancestors() {
        let temp = TempDir::new();
        let base = temp.path();
        let home = base.join("home");
        let config = base.join("config");
        let server = base.join("server");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&config).unwrap();
        fs::create_dir_all(&server).unwrap();

        assert!(matches!(
            validate_delete_target_against(&home, &config, Some(&home)),
            Err(BeebError::UnsafeDeleteTarget { .. })
        ));
        assert!(matches!(
            validate_delete_target_against(base, &config, Some(&home)),
            Err(BeebError::UnsafeDeleteTarget { .. })
        ));
        assert!(matches!(
            validate_delete_target_against(&config, &config, Some(&home)),
            Err(BeebError::UnsafeDeleteTarget { .. })
        ));
        assert!(matches!(
            validate_delete_target_against(base, &config, None),
            Err(BeebError::UnsafeDeleteTarget { .. })
        ));
        assert!(matches!(
            validate_delete_target_against(Path::new(""), &config, Some(&home)),
            Err(BeebError::UnsafeDeleteTarget { .. })
        ));
        assert!(validate_delete_target_against(&server, &config, Some(&home)).is_ok());

        #[cfg(windows)]
        let fs_root = Path::new("C:\\");
        #[cfg(not(windows))]
        let fs_root = Path::new("/");
        assert!(matches!(
            validate_delete_target_against(fs_root, &config, Some(&home)),
            Err(BeebError::UnsafeDeleteTarget { .. })
        ));
    }

    #[test]
    fn malformed_json_is_reported_and_not_overwritten() {
        let temp = TempDir::new();
        let config = temp.path().join("config");
        fs::create_dir_all(&config).unwrap();
        let servers_path = config.join(SERVERS_FILE);
        fs::write(&servers_path, "{ not valid json").unwrap();

        let result = Registry::load(&config);
        assert!(matches!(result, Err(BeebError::Json { .. })));
        assert_eq!(
            fs::read_to_string(&servers_path).unwrap(),
            "{ not valid json"
        );
    }

    #[test]
    fn failed_persist_does_not_change_state_or_leave_temp_files() {
        let temp = TempDir::new();
        let root = temp.path().join("server");
        fs::create_dir_all(&root).unwrap();
        let config = temp.path().join("config");
        let registry = Registry::load(&config).unwrap();
        fs::create_dir_all(config.join(SERVERS_FILE)).unwrap();

        let result = registry.add_server(entry(&root, "Rollback"));
        assert!(matches!(result, Err(BeebError::Io { .. })));
        assert!(registry.list_servers().is_empty());
        assert!(no_temp_files(&config));
    }

    #[test]
    fn record_timestamps_preserves_other_fields_and_persists() {
        let temp = TempDir::new();
        let root = temp.path().join("server");
        fs::create_dir_all(&root).unwrap();
        let config = temp.path().join("config");
        let registry = Registry::load(&config).unwrap();
        let added = registry.add_server(entry(&root, "Timed")).unwrap();

        let mut renamed = added.clone();
        renamed.name = "Timed Renamed".to_string();
        registry.update_server(renamed).unwrap();

        let started = Utc::now();
        let stopped = started + chrono::Duration::seconds(5);
        registry.record_started(&added.id, started).unwrap();
        registry.record_stopped(&added.id, stopped).unwrap();

        let stored = registry.get_server(&added.id).unwrap();
        assert_eq!(stored.name, "Timed Renamed");
        assert_eq!(stored.last_started_at, Some(started));
        assert_eq!(stored.last_stopped_at, Some(stopped));
        assert!(no_temp_files(&config));
        assert_eq!(
            Registry::load(&config)
                .unwrap()
                .get_server(&added.id)
                .unwrap(),
            stored
        );

        assert!(matches!(
            registry.record_started("missing", started),
            Err(BeebError::ServerNotFound { .. })
        ));
    }

    #[test]
    fn enum_wire_formats_are_stable() {
        let target = LaunchTarget::Jar {
            jar_path: PathBuf::from("server.jar"),
        };
        let value = serde_json::to_value(target).unwrap();
        assert_eq!(value["type"], "jar");
        assert_eq!(value["jar_path"], "server.jar");
        assert_eq!(
            serde_json::to_value(ServerLoader::NeoForge).unwrap(),
            "neoforge"
        );
        assert_eq!(
            serde_json::to_value(ServerLoader::BungeeCord).unwrap(),
            "bungeecord"
        );
        assert_eq!(
            serde_json::to_value(GcPreset::AikarG1GC).unwrap(),
            "aikar_g1gc"
        );
        assert_eq!(serde_json::to_value(Theme::System).unwrap(), "system");

        let error = BeebError::EulaNotAccepted {
            server_id: "abc".to_string(),
        };
        let value = serde_json::to_value(error).unwrap();
        assert_eq!(value["kind"], "eula_not_accepted");
        assert_eq!(value["server_id"], "abc");
    }
}
