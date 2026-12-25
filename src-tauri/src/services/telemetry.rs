use crate::models::{ServerEntry, ServerStatus, TelemetrySnapshot};
use crate::services::detector::read_properties_file;
use crate::services::process::{ProcessManager, ServerEvent};
use crate::services::rcon::{query_tps, RconConfig};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::JoinSet;

pub(crate) const TELEMETRY_INTERVAL: Duration = Duration::from_secs(2);
const SLP_TIMEOUT: Duration = Duration::from_millis(500);
const OVERLOAD_WINDOW: Duration = Duration::from_secs(60);
const MAX_SLP_PACKET_BYTES: i32 = 1_048_576;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SlpStatus {
    pub online: u32,
    pub max: u32,
    pub sample_names: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ProcessSample {
    pub cpu_percent: Option<f32>,
    pub memory_bytes: Option<u64>,
}

pub(crate) struct SysinfoSampler {
    system: Option<System>,
    seen_pids: HashSet<u32>,
    logical_cores: u32,
}

impl SysinfoSampler {
    pub(crate) fn new() -> Self {
        Self {
            system: System::new().ok(),
            seen_pids: HashSet::new(),
            logical_cores: logical_core_count(),
        }
    }

    pub(crate) fn logical_cores(&self) -> u32 {
        self.logical_cores
    }

    pub(crate) fn sample(&mut self, roots: &[u32]) -> HashMap<u32, ProcessSample> {
        let Some(system) = self.system.as_mut() else {
            return HashMap::new();
        };

        // A cheap topology-only pass discovers children without refreshing metrics for unrelated processes.
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing(),
        );

        let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
        for (pid, process) in system.processes() {
            if let Some(parent) = process.parent() {
                children
                    .entry(parent.as_u32())
                    .or_default()
                    .push(pid.as_u32());
            }
        }

        let mut trees: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut all_pids = HashSet::new();
        for root in roots {
            let tree = collect_process_tree(*root, &children);
            all_pids.extend(tree.iter().copied());
            trees.insert(*root, tree);
        }
        if all_pids.is_empty() {
            self.seen_pids.clear();
            return HashMap::new();
        }

        let pids_to_refresh: Vec<Pid> = all_pids.iter().copied().map(Pid::from_u32).collect();
        system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&pids_to_refresh),
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );

        self.seen_pids.retain(|pid| all_pids.contains(pid));
        let mut samples = HashMap::new();
        for (root, tree) in &trees {
            let mut found = false;
            let mut total_cpu = 0.0f32;
            let mut total_memory = 0u64;
            let mut has_new_pid = false;
            for pid in tree {
                let Some(process) = system.process(Pid::from_u32(*pid)) else {
                    continue;
                };
                found = true;
                total_cpu += process.cpu_usage();
                total_memory += process.memory();
                if !self.seen_pids.contains(pid) {
                    has_new_pid = true;
                }
            }
            if found {
                let cpu_percent = if has_new_pid {
                    None
                } else {
                    Some(normalize_cpu(total_cpu, self.logical_cores))
                };
                samples.insert(
                    *root,
                    ProcessSample {
                        cpu_percent,
                        memory_bytes: Some(total_memory),
                    },
                );
            }
            self.seen_pids.extend(tree.iter().copied());
        }
        samples
    }
}

pub async fn run(manager: ProcessManager) {
    let sampler = Arc::new(Mutex::new(SysinfoSampler::new()));
    let mut interval = tokio::time::interval(TELEMETRY_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    interval.tick().await;
    loop {
        interval.tick().await;
        telemetry_tick(&manager, &sampler).await;
    }
}

pub(crate) async fn telemetry_tick(manager: &ProcessManager, sampler: &Arc<Mutex<SysinfoSampler>>) {
    let targets = manager.telemetry_targets().await;
    if targets.is_empty() {
        return;
    }

    let roots: Vec<u32> = targets.iter().map(|target| target.pid).collect();
    let sampler_for_blocking = sampler.clone();
    let samples = tokio::task::spawn_blocking(move || {
        let mut guard = sampler_for_blocking
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.sample(&roots)
    })
    .await
    .unwrap_or_default();
    let logical_cores = sampler
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .logical_cores();

    let mut tasks = JoinSet::new();
    for target in targets {
        let manager = manager.clone();
        let sample = samples.get(&target.pid).copied().unwrap_or_default();
        tasks.spawn(async move {
            let Ok(entry) = manager.registry().get_server(&target.server_id) else {
                return;
            };
            let properties = read_properties_file(&entry.root_dir.join("server.properties"));
            let port = property(&properties, "server-port")
                .and_then(|value| value.trim().parse::<u16>().ok())
                .filter(|port| *port > 0)
                // shortcut: 25565 assumes one server per port config, upgrade only if per-server binding is added
                .unwrap_or(25565);
            let property_max_players = property(&properties, "max-players")
                .and_then(|value| value.trim().parse::<u32>().ok())
                .unwrap_or(20);

            let (slp, tps) = if target.status == ServerStatus::Online {
                let rcon = rcon_config(&entry, &properties);
                let slp_future = query_slp(port);
                let rcon_future = async {
                    match rcon {
                        Some(config) => query_tps(&config).await,
                        None => None,
                    }
                };
                tokio::join!(slp_future, rcon_future)
            } else {
                (None, None)
            };

            let log_count = u32::try_from(target.log_players.len()).unwrap_or(u32::MAX);
            let (players_online, max_players, player_names) = match slp {
                Some(status) => (
                    Some(status.online),
                    Some(status.max),
                    if status.online == 0 {
                        Vec::new()
                    } else if status.sample_names.is_empty() {
                        target.log_players.clone()
                    } else {
                        status.sample_names
                    },
                ),
                None => (
                    Some(log_count),
                    Some(property_max_players),
                    target.log_players.clone(),
                ),
            };

            let snapshot = TelemetrySnapshot {
                server_id: target.server_id.clone(),
                cpu_percent: sample.cpu_percent,
                memory_bytes: sample.memory_bytes,
                logical_cores,
                uptime_seconds: target.started_at.elapsed().as_secs(),
                players_online,
                max_players,
                player_names,
                tps,
                overloaded: overloaded_within(
                    target.last_overload,
                    Instant::now(),
                    OVERLOAD_WINDOW,
                ),
            };
            if manager.status(&target.server_id).await.is_active() {
                manager.publish(ServerEvent::Telemetry(snapshot));
            }
        });
    }
    while tasks.join_next().await.is_some() {}
}

fn logical_core_count() -> u32 {
    std::thread::available_parallelism()
        .map(|count| u32::try_from(count.get()).unwrap_or(u32::MAX))
        .unwrap_or(1)
}

fn normalize_cpu(total_cpu_percent: f32, logical_cores: u32) -> f32 {
    if !total_cpu_percent.is_finite() || total_cpu_percent <= 0.0 {
        return 0.0;
    }
    (total_cpu_percent / logical_cores.max(1) as f32).clamp(0.0, 100.0)
}

fn overloaded_within(last_overload: Option<Instant>, now: Instant, window: Duration) -> bool {
    last_overload.is_some_and(|at| now.saturating_duration_since(at) <= window)
}

fn collect_process_tree(root: u32, children: &HashMap<u32, Vec<u32>>) -> Vec<u32> {
    let mut result = Vec::new();
    let mut visited = HashSet::new();
    let mut queue = VecDeque::from([root]);
    while let Some(pid) = queue.pop_front() {
        if !visited.insert(pid) {
            continue;
        }
        result.push(pid);
        if let Some(next) = children.get(&pid) {
            queue.extend(next.iter().copied());
        }
    }
    result
}

fn property<'a>(properties: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
    properties
        .iter()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(key))
        .map(|(_, value)| value.as_str())
}

pub(crate) fn rcon_config(
    entry: &ServerEntry,
    properties: &HashMap<String, String>,
) -> Option<RconConfig> {
    if !entry.rcon_telemetry_enabled {
        return None;
    }
    if !property(properties, "enable-rcon")
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"))
    {
        return None;
    }
    let password = property(properties, "rcon.password")?;
    if password.trim().is_empty() {
        return None;
    }
    let port = property(properties, "rcon.port")
        .and_then(|value| value.trim().parse::<u16>().ok())
        .filter(|port| *port > 0)
        .unwrap_or(25575);
    Some(RconConfig::new(port, password))
}

pub(crate) async fn query_slp(port: u16) -> Option<SlpStatus> {
    tokio::time::timeout(SLP_TIMEOUT, async {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let stream = TcpStream::connect(address).await.ok()?;
        let _ = stream.set_nodelay(true);
        let (mut reader, mut writer) = stream.into_split();
        writer.write_all(&handshake_packet(port)).await.ok()?;
        writer.write_all(&status_request_packet()).await.ok()?;
        writer.flush().await.ok()?;
        let response = read_slp_packet(&mut reader).await?;
        parse_slp_response(&response)
    })
    .await
    .ok()
    .flatten()
}

fn write_varint(output: &mut Vec<u8>, value: i32) {
    let mut value = value as u32;
    loop {
        if value & !0x7F == 0 {
            output.push(value as u8);
            break;
        }
        output.push(((value & 0x7F) as u8) | 0x80);
        value >>= 7;
    }
}

fn write_string(output: &mut Vec<u8>, text: &str) {
    write_varint(output, text.len() as i32);
    output.extend_from_slice(text.as_bytes());
}

fn packet_with_id(id: i32, payload: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(1 + payload.len());
    write_varint(&mut body, id);
    body.extend_from_slice(payload);
    let mut packet = Vec::with_capacity(body.len() + 5);
    write_varint(&mut packet, body.len() as i32);
    packet.extend_from_slice(&body);
    packet
}

fn handshake_packet(port: u16) -> Vec<u8> {
    let mut payload = Vec::new();
    write_varint(&mut payload, 0);
    write_string(&mut payload, "127.0.0.1");
    payload.extend_from_slice(&port.to_be_bytes());
    write_varint(&mut payload, 1);
    packet_with_id(0, &payload)
}

fn status_request_packet() -> Vec<u8> {
    packet_with_id(0, &[])
}

fn read_varint_sync(bytes: &[u8]) -> Option<(i32, usize)> {
    let mut result = 0u32;
    for index in 0..5 {
        let byte = *bytes.get(index)?;
        result |= u32::from(byte & 0x7F) << (7 * index);
        if byte & 0x80 == 0 {
            return Some((result as i32, index + 1));
        }
    }
    None
}

async fn read_varint_async<R: AsyncRead + Unpin>(reader: &mut R) -> Option<i32> {
    let mut result = 0u32;
    for index in 0..5 {
        let mut byte = [0u8; 1];
        reader.read_exact(&mut byte).await.ok()?;
        result |= u32::from(byte[0] & 0x7F) << (7 * index);
        if byte[0] & 0x80 == 0 {
            return Some(result as i32);
        }
    }
    None
}

async fn read_slp_packet<R: AsyncRead + Unpin>(reader: &mut R) -> Option<Vec<u8>> {
    let length = read_varint_async(reader).await?;
    if length <= 0 || length > MAX_SLP_PACKET_BYTES {
        return None;
    }
    let mut bytes = vec![0u8; length as usize];
    reader.read_exact(&mut bytes).await.ok()?;
    Some(bytes)
}

fn parse_slp_response(packet: &[u8]) -> Option<SlpStatus> {
    let (packet_id, consumed) = read_varint_sync(packet)?;
    if packet_id != 0 {
        return None;
    }
    let (json_length, length_bytes) = read_varint_sync(packet.get(consumed..)?)?;
    if json_length < 0 {
        return None;
    }
    let start = consumed + length_bytes;
    let end = start.checked_add(json_length as usize)?;
    let json = packet.get(start..end)?;
    parse_slp_json(json)
}

fn parse_slp_json(json: &[u8]) -> Option<SlpStatus> {
    let value: Value = serde_json::from_slice(json).ok()?;
    let players = value.get("players")?;
    let online = u32::try_from(players.get("online")?.as_u64()?).ok()?;
    let max = u32::try_from(players.get("max")?.as_u64()?).ok()?;
    let sample_names = players
        .get("sample")
        .and_then(Value::as_array)
        .map(|sample| {
            sample
                .iter()
                .filter_map(|player| player.get("name").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    Some(SlpStatus {
        online,
        max,
        sample_names,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{LaunchTarget, ServerLoader};
    use std::path::PathBuf;
    use tokio::net::TcpListener;

    fn server_entry() -> ServerEntry {
        ServerEntry::new(
            "Test",
            PathBuf::from("."),
            LaunchTarget::Jar {
                jar_path: PathBuf::from("server.jar"),
            },
            ServerLoader::Paper,
            Some("1.21.1".to_string()),
        )
    }

    fn properties(entries: &[(&str, &str)]) -> HashMap<String, String> {
        entries
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn normalizes_cpu_by_logical_cores() {
        assert_eq!(normalize_cpu(400.0, 4), 100.0);
        assert_eq!(normalize_cpu(200.0, 4), 50.0);
        assert_eq!(normalize_cpu(200.0, 0), 100.0);
        assert_eq!(normalize_cpu(f32::NAN, 4), 0.0);
    }

    #[test]
    fn overload_window_expires_after_sixty_seconds() {
        let now = Instant::now();
        assert!(overloaded_within(Some(now), now, OVERLOAD_WINDOW));
        let at_limit = now.checked_sub(Duration::from_secs(60)).unwrap();
        assert!(overloaded_within(Some(at_limit), now, OVERLOAD_WINDOW));
        let expired = now.checked_sub(Duration::from_secs(61)).unwrap();
        assert!(!overloaded_within(Some(expired), now, OVERLOAD_WINDOW));
        assert!(!overloaded_within(None, now, OVERLOAD_WINDOW));
    }

    #[test]
    fn collects_descendant_pids_without_looping_on_cycles() {
        let children = HashMap::from([(1, vec![2, 3]), (2, vec![4]), (4, vec![1])]);
        let tree = collect_process_tree(1, &children);
        assert_eq!(tree, vec![1, 2, 3, 4]);
    }

    #[test]
    fn rcon_requires_opt_in_and_complete_config() {
        let mut entry = server_entry();
        let complete = properties(&[
            ("enable-rcon", "true"),
            ("rcon.port", "25576"),
            ("rcon.password", "secret"),
        ]);

        assert!(rcon_config(&entry, &complete).is_none());
        entry.rcon_telemetry_enabled = true;
        assert!(rcon_config(&entry, &complete).is_some());
        assert!(rcon_config(
            &entry,
            &properties(&[("enable-rcon", "false"), ("rcon.password", "x")])
        )
        .is_none());
        assert!(rcon_config(
            &entry,
            &properties(&[("enable-rcon", "true"), ("rcon.password", "  ")])
        )
        .is_none());
        assert!(rcon_config(&entry, &properties(&[("enable-rcon", "true")])).is_none());

        let default_port = properties(&[("enable-rcon", "true"), ("rcon.password", "secret")]);
        assert!(rcon_config(&entry, &default_port).is_some());
    }

    #[test]
    fn parses_slp_status_packet() {
        let json =
            r#"{"players":{"online":2,"max":20,"sample":[{"name":"Alex"},{"name":"Steve"}]}}"#;
        let mut body = Vec::new();
        write_varint(&mut body, 0);
        write_string(&mut body, json);
        assert_eq!(
            parse_slp_response(&body),
            Some(SlpStatus {
                online: 2,
                max: 20,
                sample_names: vec!["Alex".to_string(), "Steve".to_string()],
            })
        );
        assert_eq!(parse_slp_response(&[0x01, 0x00]), None);
    }

    #[tokio::test]
    async fn queries_slp_against_local_status_server() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let (mut reader, mut writer) = stream.into_split();
            let handshake = read_slp_packet(&mut reader).await.unwrap();
            let request = read_slp_packet(&mut reader).await.unwrap();
            assert_eq!(request, vec![0x00]);
            let (protocol, _) = read_varint_sync(&handshake).unwrap();
            assert_eq!(protocol, 0);
            let json = r#"{"players":{"online":1,"max":10,"sample":[{"name":"Alex"}]}}"#;
            let mut body = Vec::new();
            write_varint(&mut body, 0);
            write_string(&mut body, json);
            let mut response = Vec::new();
            write_varint(&mut response, body.len() as i32);
            response.extend_from_slice(&body);
            writer.write_all(&response).await.unwrap();
        });

        assert_eq!(
            query_slp(port).await,
            Some(SlpStatus {
                online: 1,
                max: 10,
                sample_names: vec!["Alex".to_string()],
            })
        );
        handle.await.unwrap();
    }
}
