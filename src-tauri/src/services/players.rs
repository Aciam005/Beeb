use crate::models::{
    BannedPlayerEntry, BeebError, OnlinePlayer, OperatorEntry, PlayerAction, PlayersSnapshot,
    ServerEntry, ServerStatus, WhitelistEntry,
};
use crate::services::detector::read_properties_file;
use crate::services::process::ProcessManager;
use crate::services::telemetry::query_slp;
use crate::services::write_json_atomic;
use chrono::Utc;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

const WHITELIST_FILE: &str = "whitelist.json";
const OPS_FILE: &str = "ops.json";
const BANNED_FILE: &str = "banned-players.json";
const USERCACHE_FILE: &str = "usercache.json";
const ONLINE_COMMAND_WAIT: Duration = Duration::from_secs(2);
const ONLINE_POLL_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Default)]
struct PlayerFiles {
    whitelist: Vec<Value>,
    ops: Vec<Value>,
    banned: Vec<Value>,
    usercache: Vec<Value>,
}

struct KnownPlayer {
    name: String,
    uuid: String,
}

pub async fn list_players(
    entry: &ServerEntry,
    manager: &ProcessManager,
) -> Result<PlayersSnapshot, BeebError> {
    build_snapshot(entry, manager).await
}

pub async fn apply_player_action(
    entry: &ServerEntry,
    manager: &ProcessManager,
    action: PlayerAction,
    player_name: &str,
) -> Result<PlayersSnapshot, BeebError> {
    let player_name = player_name.trim();
    validate_player_name(player_name)?;
    let status = manager.status(&entry.id).await;
    match status {
        ServerStatus::Online => {
            let command = match action {
                PlayerAction::Op => format!("op {player_name}"),
                PlayerAction::Deop => format!("deop {player_name}"),
                PlayerAction::Kick => format!("kick {player_name}"),
                PlayerAction::Ban => format!("ban {player_name}"),
                PlayerAction::Pardon => format!("pardon {player_name}"),
                PlayerAction::WhitelistAdd => format!("whitelist add {player_name}"),
                PlayerAction::WhitelistRemove => format!("whitelist remove {player_name}"),
            };
            manager.send_command(&entry.id, &command).await?;
            if matches!(action, PlayerAction::Kick) {
                wait_for_live_leave(manager, &entry.id, player_name).await;
            } else {
                wait_for_file_effect(&entry.root_dir, action, player_name).await;
            }
        }
        ServerStatus::Starting | ServerStatus::Stopping => {
            return Err(BeebError::ServerBusy {
                id: entry.id.clone(),
            });
        }
        ServerStatus::Stopped | ServerStatus::Crashed => {
            apply_offline_action(&entry.root_dir, action, player_name)?;
        }
    }
    build_snapshot(entry, manager).await
}

async fn build_snapshot(
    entry: &ServerEntry,
    manager: &ProcessManager,
) -> Result<PlayersSnapshot, BeebError> {
    let files = read_player_files(&entry.root_dir)?;
    let operators = operators_from(&files.ops);
    let whitelist = whitelist_from(&files.whitelist);
    let banned = banned_from(&files.banned);
    let op_names: HashSet<String> = operators
        .iter()
        .map(|entry| entry.name.to_ascii_lowercase())
        .collect();
    let known = known_players(&files);

    let mut online = Vec::new();
    let mut seen = HashSet::new();
    for live in manager.live_players(&entry.id).await {
        let key = live.name.to_ascii_lowercase();
        if !seen.insert(key.clone()) {
            continue;
        }
        let resolved = find_known(&known, &live.name);
        online.push(OnlinePlayer {
            name: live.name,
            uuid: resolved.map(|player| player.uuid.clone()),
            is_op: op_names.contains(&key),
            session_seconds: Some(live.joined_at.elapsed().as_secs()),
        });
    }

    if manager.status(&entry.id).await == ServerStatus::Online {
        let properties = read_properties_file(&entry.root_dir.join("server.properties"));
        let port = properties
            .get("server-port")
            .and_then(|value| value.trim().parse::<u16>().ok())
            .filter(|port| *port > 0)
            .unwrap_or(25565);
        if let Some(status) = query_slp(port).await {
            for name in status.sample_names {
                let key = name.to_ascii_lowercase();
                if !seen.insert(key.clone()) {
                    continue;
                }
                let resolved = find_known(&known, &name);
                online.push(OnlinePlayer {
                    name,
                    uuid: resolved.map(|player| player.uuid.clone()),
                    is_op: op_names.contains(&key),
                    session_seconds: None,
                });
            }
        }
    }

    Ok(PlayersSnapshot {
        online,
        whitelist,
        operators,
        banned,
    })
}

fn read_player_files(root: &Path) -> Result<PlayerFiles, BeebError> {
    Ok(PlayerFiles {
        whitelist: read_json_array(&root.join(WHITELIST_FILE))?,
        ops: read_json_array(&root.join(OPS_FILE))?,
        banned: read_json_array(&root.join(BANNED_FILE))?,
        usercache: read_json_array(&root.join(USERCACHE_FILE))?,
    })
}

fn read_json_array(path: &Path) -> Result<Vec<Value>, BeebError> {
    match fs::read(path) {
        Ok(bytes) => {
            let value: Value = serde_json::from_slice(&bytes).map_err(|error| BeebError::Json {
                message: format!("{}: {error}", path.display()),
            })?;
            match value {
                Value::Array(items) => Ok(items),
                _ => Err(invalid_input(format!(
                    "{} must contain a JSON array.",
                    path.display()
                ))),
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(BeebError::Io {
            message: format!("Failed to read {}: {error}", path.display()),
        }),
    }
}

fn whitelist_from(values: &[Value]) -> Vec<WhitelistEntry> {
    values
        .iter()
        .filter_map(|value| {
            let name = string_field(value, "name");
            (!name.is_empty()).then(|| WhitelistEntry {
                uuid: string_field(value, "uuid"),
                name,
            })
        })
        .collect()
}

fn operators_from(values: &[Value]) -> Vec<OperatorEntry> {
    values
        .iter()
        .filter_map(|value| {
            let name = string_field(value, "name");
            (!name.is_empty()).then(|| OperatorEntry {
                uuid: string_field(value, "uuid"),
                name,
                level: value
                    .get("level")
                    .and_then(Value::as_u64)
                    .and_then(|level| u32::try_from(level).ok())
                    .unwrap_or(4),
                bypasses_player_limit: value
                    .get("bypassesPlayerLimit")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect()
}

fn banned_from(values: &[Value]) -> Vec<BannedPlayerEntry> {
    values
        .iter()
        .filter_map(|value| {
            let name = string_field(value, "name");
            (!name.is_empty()).then(|| BannedPlayerEntry {
                uuid: string_field(value, "uuid"),
                name,
                created: string_field(value, "created"),
                source: string_field(value, "source"),
                expires: string_field(value, "expires"),
                reason: string_field(value, "reason"),
            })
        })
        .collect()
}

fn known_players(files: &PlayerFiles) -> Vec<KnownPlayer> {
    let mut known = Vec::new();
    for values in [
        &files.usercache,
        &files.whitelist,
        &files.ops,
        &files.banned,
    ] {
        for value in values {
            let name = string_field(value, "name");
            let uuid = string_field(value, "uuid");
            if !name.is_empty() && !uuid.is_empty() {
                known.push(KnownPlayer { name, uuid });
            }
        }
    }
    known
}

fn find_known<'a>(known: &'a [KnownPlayer], name: &str) -> Option<&'a KnownPlayer> {
    known
        .iter()
        .find(|player| player.name.eq_ignore_ascii_case(name))
}

fn string_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn apply_offline_action(
    root: &Path,
    action: PlayerAction,
    player_name: &str,
) -> Result<(), BeebError> {
    let mut files = read_player_files(root)?;
    let target_name;
    let target_uuid;
    let (file_name, array, should_add) = match action {
        PlayerAction::Kick => {
            return Err(invalid_input(
                "Players can only be kicked while the server is online.",
            ));
        }
        PlayerAction::Op => {
            let player = resolve_player(&files, player_name)?;
            target_name = player.name;
            target_uuid = player.uuid;
            (OPS_FILE, &mut files.ops, true)
        }
        PlayerAction::Deop => {
            target_name = player_name.to_string();
            target_uuid = String::new();
            (OPS_FILE, &mut files.ops, false)
        }
        PlayerAction::Ban => {
            let player = resolve_player(&files, player_name)?;
            target_name = player.name;
            target_uuid = player.uuid;
            (BANNED_FILE, &mut files.banned, true)
        }
        PlayerAction::Pardon => {
            target_name = player_name.to_string();
            target_uuid = String::new();
            (BANNED_FILE, &mut files.banned, false)
        }
        PlayerAction::WhitelistAdd => {
            let player = resolve_player(&files, player_name)?;
            target_name = player.name;
            target_uuid = player.uuid;
            (WHITELIST_FILE, &mut files.whitelist, true)
        }
        PlayerAction::WhitelistRemove => {
            target_name = player_name.to_string();
            target_uuid = String::new();
            (WHITELIST_FILE, &mut files.whitelist, false)
        }
    };

    let existing = array.iter().position(|value| {
        string_field(value, "name").eq_ignore_ascii_case(&target_name)
            || (!target_uuid.is_empty()
                && string_field(value, "uuid").eq_ignore_ascii_case(&target_uuid))
    });

    if should_add {
        if existing.is_some() {
            return Ok(());
        }
        let new_entry = match action {
            PlayerAction::Op => json!({
                "uuid": target_uuid,
                "name": target_name,
                "level": 4,
                "bypassesPlayerLimit": false
            }),
            PlayerAction::Ban => json!({
                "uuid": target_uuid,
                "name": target_name,
                "created": Utc::now().format("%Y-%m-%d %H:%M:%S +0000").to_string(),
                "source": "Beeb",
                "expires": "forever",
                "reason": "Banned by Beeb."
            }),
            _ => json!({
                "uuid": target_uuid,
                "name": target_name
            }),
        };
        array.push(new_entry);
    } else {
        let Some(index) = existing else {
            return Err(invalid_input(format!(
                "{target_name} is not present in {file_name}."
            )));
        };
        array.remove(index);
    }

    write_json_atomic(&root.join(file_name), array)
}

fn resolve_player(files: &PlayerFiles, name: &str) -> Result<KnownPlayer, BeebError> {
    let known = known_players(files);
    find_known(&known, name)
        .map(|player| KnownPlayer {
            name: player.name.clone(),
            uuid: player.uuid.clone(),
        })
        .ok_or_else(|| BeebError::PlayerUuidUnknown {
            name: name.to_string(),
        })
}

async fn wait_for_file_effect(root: &Path, action: PlayerAction, player_name: &str) {
    let Some((file_name, expect_present)) = action_target(action) else {
        return;
    };
    let path = root.join(file_name);
    let mut interval = tokio::time::interval(ONLINE_POLL_INTERVAL);
    for _ in 0..(ONLINE_COMMAND_WAIT.as_millis() / ONLINE_POLL_INTERVAL.as_millis()) {
        let present = read_json_array(&path)
            .map(|items| {
                items
                    .iter()
                    .any(|value| string_field(value, "name").eq_ignore_ascii_case(player_name))
            })
            .unwrap_or(false);
        if present == expect_present {
            return;
        }
        interval.tick().await;
    }
}

async fn wait_for_live_leave(manager: &ProcessManager, server_id: &str, player_name: &str) {
    let mut interval = tokio::time::interval(ONLINE_POLL_INTERVAL);
    for _ in 0..(ONLINE_COMMAND_WAIT.as_millis() / ONLINE_POLL_INTERVAL.as_millis()) {
        let still_online = manager
            .live_players(server_id)
            .await
            .iter()
            .any(|player| player.name.eq_ignore_ascii_case(player_name));
        if !still_online {
            return;
        }
        interval.tick().await;
    }
}

fn action_target(action: PlayerAction) -> Option<(&'static str, bool)> {
    match action {
        PlayerAction::Op | PlayerAction::Deop => {
            Some((OPS_FILE, matches!(action, PlayerAction::Op)))
        }
        PlayerAction::Ban | PlayerAction::Pardon => {
            Some((BANNED_FILE, matches!(action, PlayerAction::Ban)))
        }
        PlayerAction::WhitelistAdd | PlayerAction::WhitelistRemove => {
            Some((WHITELIST_FILE, matches!(action, PlayerAction::WhitelistAdd)))
        }
        PlayerAction::Kick => None,
    }
}

fn validate_player_name(name: &str) -> Result<(), BeebError> {
    if name.is_empty()
        || name.len() > 16
        || !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return Err(invalid_input(
            "Player names must be 1-16 characters using letters, digits, or underscores.",
        ));
    }
    Ok(())
}

fn invalid_input(message: impl Into<String>) -> BeebError {
    BeebError::InvalidInput {
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{LaunchTarget, ServerLoader};
    use crate::services::process::ProcessManager;
    use crate::services::registry::Registry;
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

    fn manager(temp: &TempDir) -> ProcessManager {
        let registry = Registry::load(temp.path().join("config")).unwrap();
        ProcessManager::new(registry)
    }

    #[tokio::test]
    async fn reads_lists_and_resolves_offline_actions_from_usercache() {
        let temp = TempDir::new();
        let entry = test_entry(&temp);
        fs::write(
            entry.root_dir.join(USERCACHE_FILE),
            r#"[{"name":"Alex","uuid":"11111111-1111-1111-1111-111111111111","expiresOn":"2026-01-01 00:00:00 +0000"}]"#,
        )
        .unwrap();
        fs::write(
            entry.root_dir.join(OPS_FILE),
            r#"[{"uuid":"11111111-1111-1111-1111-111111111111","name":"Alex","level":4,"bypassesPlayerLimit":false}]"#,
        )
        .unwrap();
        let manager = manager(&temp);

        let snapshot = list_players(&entry, &manager).await.unwrap();
        assert_eq!(snapshot.operators.len(), 1);
        assert_eq!(snapshot.operators[0].name, "Alex");
        assert!(snapshot.whitelist.is_empty());
        assert!(snapshot.online.is_empty());

        let snapshot = apply_player_action(&entry, &manager, PlayerAction::WhitelistAdd, "alex")
            .await
            .unwrap();
        assert_eq!(snapshot.whitelist.len(), 1);
        assert_eq!(snapshot.whitelist[0].name, "Alex");
        assert_eq!(
            snapshot.whitelist[0].uuid,
            "11111111-1111-1111-1111-111111111111"
        );

        let snapshot = apply_player_action(&entry, &manager, PlayerAction::Ban, "Alex")
            .await
            .unwrap();
        assert_eq!(snapshot.banned.len(), 1);
        assert_eq!(snapshot.banned[0].source, "Beeb");
        assert_eq!(snapshot.banned[0].expires, "forever");

        let snapshot = apply_player_action(&entry, &manager, PlayerAction::Deop, "Alex")
            .await
            .unwrap();
        assert!(snapshot.operators.is_empty());
        let snapshot = apply_player_action(&entry, &manager, PlayerAction::Pardon, "Alex")
            .await
            .unwrap();
        assert!(snapshot.banned.is_empty());
        let snapshot = apply_player_action(&entry, &manager, PlayerAction::WhitelistRemove, "Alex")
            .await
            .unwrap();
        assert!(snapshot.whitelist.is_empty());
    }

    #[tokio::test]
    async fn rejects_unknown_uuids_bad_names_and_offline_kick() {
        let temp = TempDir::new();
        let entry = test_entry(&temp);
        let manager = manager(&temp);

        let unknown = apply_player_action(&entry, &manager, PlayerAction::Op, "NeverJoined")
            .await
            .unwrap_err();
        assert!(matches!(unknown, BeebError::PlayerUuidUnknown { .. }));

        let invalid = apply_player_action(&entry, &manager, PlayerAction::WhitelistAdd, "bad name")
            .await
            .unwrap_err();
        assert!(matches!(invalid, BeebError::InvalidInput { .. }));

        let kick = apply_player_action(&entry, &manager, PlayerAction::Kick, "Alex")
            .await
            .unwrap_err();
        assert!(matches!(kick, BeebError::InvalidInput { .. }));
    }

    #[test]
    fn preserves_unknown_fields_when_editing_lists() {
        let temp = TempDir::new();
        let entry = test_entry(&temp);
        fs::write(
            entry.root_dir.join(USERCACHE_FILE),
            r#"[{"name":"Alex","uuid":"11111111-1111-1111-1111-111111111111"}]"#,
        )
        .unwrap();
        fs::write(
            entry.root_dir.join(WHITELIST_FILE),
            r#"[{"uuid":"22222222-2222-2222-2222-222222222222","name":"Steve","extra":{"keep":true}}]"#,
        )
        .unwrap();
        apply_offline_action(&entry.root_dir, PlayerAction::WhitelistAdd, "Alex").unwrap();
        let saved: Value =
            serde_json::from_slice(&fs::read(entry.root_dir.join(WHITELIST_FILE)).unwrap())
                .unwrap();
        let array = saved.as_array().unwrap();
        assert_eq!(array.len(), 2);
        assert_eq!(array[0]["extra"]["keep"], json!(true));
    }
}
