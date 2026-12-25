use regex::Regex;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

const RCON_TIMEOUT: Duration = Duration::from_millis(500);
const RCON_PACKET_TYPE_AUTH: i32 = 3;
const RCON_PACKET_TYPE_AUTH_RESPONSE: i32 = 2;
const RCON_PACKET_TYPE_EXEC: i32 = 2;
const RCON_PACKET_TYPE_RESPONSE: i32 = 0;
const MAX_RCON_PACKET_BYTES: usize = 16 * 1024;

#[derive(Clone)]
pub struct RconConfig {
    port: u16,
    password: String,
}

impl RconConfig {
    pub fn new(port: u16, password: impl Into<String>) -> Self {
        Self {
            port,
            password: password.into(),
        }
    }
}

struct RconPacket {
    id: i32,
    kind: i32,
    body: String,
}

/// Queries TPS over RCON. Paper/Spigot-style `tps` is preferred; vanilla
/// `tick query` is only sent when `tps` does not yield a value.
pub async fn query_tps(config: &RconConfig) -> Option<f64> {
    tokio::time::timeout(RCON_TIMEOUT, async {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, config.port));
        let stream = TcpStream::connect(address).await.ok()?;
        let _ = stream.set_nodelay(true);
        let (mut reader, mut writer) = stream.into_split();

        write_packet(&mut writer, 1, RCON_PACKET_TYPE_AUTH, &config.password)
            .await
            .ok()?;
        let auth = read_packet(&mut reader).await.ok()?;
        if auth.kind != RCON_PACKET_TYPE_AUTH_RESPONSE || auth.id == -1 {
            return None;
        }

        write_packet(&mut writer, 2, RCON_PACKET_TYPE_EXEC, "tps")
            .await
            .ok()?;
        let tps_response = read_packet(&mut reader).await.ok()?;
        if tps_response.id == 2 && tps_response.kind == RCON_PACKET_TYPE_RESPONSE {
            if let Some(tps) = parse_tps_output(&tps_response.body) {
                return Some(tps);
            }
        }

        write_packet(&mut writer, 3, RCON_PACKET_TYPE_EXEC, "tick query")
            .await
            .ok()?;
        let tick_response = read_packet(&mut reader).await.ok()?;
        if tick_response.id == 3 && tick_response.kind == RCON_PACKET_TYPE_RESPONSE {
            return parse_tick_query_output(&tick_response.body);
        }
        None
    })
    .await
    .ok()
    .flatten()
}

async fn write_packet<W: AsyncWrite + Unpin>(
    writer: &mut W,
    id: i32,
    kind: i32,
    body: &str,
) -> std::io::Result<()> {
    let body = body.as_bytes();
    let length = 4 + 4 + body.len() + 2;
    let mut packet = Vec::with_capacity(4 + length);
    packet.extend_from_slice(&(length as i32).to_le_bytes());
    packet.extend_from_slice(&id.to_le_bytes());
    packet.extend_from_slice(&kind.to_le_bytes());
    packet.extend_from_slice(body);
    packet.extend_from_slice(&[0, 0]);
    writer.write_all(&packet).await?;
    writer.flush().await
}

async fn read_packet<R: AsyncRead + Unpin>(reader: &mut R) -> std::io::Result<RconPacket> {
    let mut length_bytes = [0u8; 4];
    reader.read_exact(&mut length_bytes).await?;
    let length = i32::from_le_bytes(length_bytes);
    if length < 10 || length as usize > MAX_RCON_PACKET_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "invalid RCON packet length",
        ));
    }
    let mut bytes = vec![0u8; length as usize];
    reader.read_exact(&mut bytes).await?;
    let id = i32::from_le_bytes(bytes[0..4].try_into().expect("packet id"));
    let kind = i32::from_le_bytes(bytes[4..8].try_into().expect("packet type"));
    let payload_end = bytes.len().saturating_sub(2);
    let mut body = &bytes[8..payload_end];
    while body.last() == Some(&0) {
        body = &body[..body.len() - 1];
    }
    Ok(RconPacket {
        id,
        kind,
        body: String::from_utf8_lossy(body).into_owned(),
    })
}

fn strip_minecraft_colors(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '§' {
            let _ = chars.next();
        } else {
            output.push(ch);
        }
    }
    output
}

fn parse_tps_output(output: &str) -> Option<f64> {
    static TPS_RE: OnceLock<Regex> = OnceLock::new();
    let regex = TPS_RE.get_or_init(|| {
        Regex::new(r"(?i)TPS from last [^:]*:\s*([0-9]+(?:\.[0-9]+)?)").expect("valid TPS regex")
    });
    let clean = strip_minecraft_colors(output);
    let value = regex
        .captures(&clean)?
        .get(1)?
        .as_str()
        .parse::<f64>()
        .ok()?;
    value.is_finite().then_some(value)
}

fn parse_tick_query_output(output: &str) -> Option<f64> {
    static TARGET_RE: OnceLock<Regex> = OnceLock::new();
    static AVERAGE_RE: OnceLock<Regex> = OnceLock::new();
    let clean = strip_minecraft_colors(output);
    if clean.to_ascii_lowercase().contains("frozen") {
        return Some(0.0);
    }
    let target_regex = TARGET_RE.get_or_init(|| {
        Regex::new(r"(?i)Target tick rate:\s*([0-9]+(?:\.[0-9]+)?)\s*per second")
            .expect("valid tick rate regex")
    });
    let average_regex = AVERAGE_RE.get_or_init(|| {
        Regex::new(r"(?i)Average time per tick:\s*([0-9]+(?:\.[0-9]+)?)\s*ms")
            .expect("valid average tick time regex")
    });
    let target = target_regex
        .captures(&clean)?
        .get(1)?
        .as_str()
        .parse::<f64>()
        .ok()?;
    let average_ms = average_regex
        .captures(&clean)?
        .get(1)?
        .as_str()
        .parse::<f64>()
        .ok()?;
    if !target.is_finite() || !average_ms.is_finite() || target <= 0.0 || average_ms <= 0.0 {
        return None;
    }
    Some(target.min(1_000.0 / average_ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    fn packet(id: i32, kind: i32, body: &str) -> Vec<u8> {
        let body = body.as_bytes();
        let length = 4 + 4 + body.len() + 2;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&(length as i32).to_le_bytes());
        bytes.extend_from_slice(&id.to_le_bytes());
        bytes.extend_from_slice(&kind.to_le_bytes());
        bytes.extend_from_slice(body);
        bytes.extend_from_slice(&[0, 0]);
        bytes
    }

    async fn mock_rcon(
        listen: TcpListener,
        responses: Vec<String>,
        received: std::sync::Arc<tokio::sync::Mutex<Vec<String>>>,
    ) {
        let (stream, _) = listen.accept().await.unwrap();
        let (mut reader, mut writer) = stream.into_split();
        let auth = read_packet(&mut reader).await.unwrap();
        assert_eq!(auth.kind, RCON_PACKET_TYPE_AUTH);
        writer
            .write_all(&packet(auth.id, RCON_PACKET_TYPE_AUTH_RESPONSE, ""))
            .await
            .unwrap();
        for response in &responses {
            let request = read_packet(&mut reader).await.unwrap();
            received.lock().await.push(request.body);
            writer
                .write_all(&packet(request.id, RCON_PACKET_TYPE_RESPONSE, response))
                .await
                .unwrap();
        }
    }

    async fn start_mock(
        responses: Vec<String>,
    ) -> (
        u16,
        std::sync::Arc<tokio::sync::Mutex<Vec<String>>>,
        tokio::task::JoinHandle<()>,
    ) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let received = std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new()));
        let handle = tokio::spawn(mock_rcon(listener, responses, received.clone()));
        (port, received, handle)
    }

    #[test]
    fn parses_paper_tps_with_colors() {
        assert_eq!(
            parse_tps_output("§6TPS from last 1m, 5m, 15m: §a20.0, §a19.8, §a19.5"),
            Some(20.0)
        );
        assert_eq!(
            parse_tps_output("TPS from last 5s, 1m, 5m, 15m: 18.75, 19.4, 19.8, 20.0"),
            Some(18.75)
        );
        assert_eq!(parse_tps_output("Unknown command"), None);
    }

    #[test]
    fn parses_vanilla_tick_query() {
        let output = "[21:45:05] [Server thread/INFO]: The game runs normally\nTarget tick rate: 20.0 per second.\nAverage time per tick: 1.0ms (Target: 50.0ms)\nPercentiles: P50: 0.9ms P95: 1.3ms P99: 4.0ms, sample: 100";
        assert_eq!(parse_tick_query_output(output), Some(20.0));
        let lagging =
            "Target tick rate: 20.0 per second.\nAverage time per tick: 60.0ms (Target: 50.0ms)";
        assert_eq!(parse_tick_query_output(lagging), Some(1000.0 / 60.0));
        let custom_rate = "Target tick rate: 10.0 per second.\nAverage time per tick: 1.0ms";
        assert_eq!(parse_tick_query_output(custom_rate), Some(10.0));
        assert_eq!(
            parse_tick_query_output("The game is frozen\nTarget tick rate: 20.0 per second."),
            Some(0.0)
        );
        assert_eq!(
            parse_tick_query_output(
                "Target tick rate: 20.0 per second.\nAverage time per tick: 0.0ms"
            ),
            None
        );
        assert_eq!(parse_tick_query_output("Unknown command"), None);
    }

    #[tokio::test]
    async fn prefers_tps_and_does_not_send_tick_query_when_it_works() {
        let (port, received, handle) = start_mock(vec![
            "§6TPS from last 1m, 5m, 15m: §a19.5, §a20.0, §a20.0".to_string(),
        ])
        .await;
        let tps = query_tps(&RconConfig::new(port, "secret")).await;
        assert_eq!(tps, Some(19.5));
        handle.await.unwrap();
        assert_eq!(*received.lock().await, vec!["tps".to_string()]);
    }

    #[tokio::test]
    async fn falls_back_to_tick_query_after_tps_fails() {
        let (port, received, handle) = start_mock(vec![
            "Unknown command".to_string(),
            "The game runs normally\nTarget tick rate: 20.0 per second.\nAverage time per tick: 50.0ms".to_string(),
        ])
        .await;
        let tps = query_tps(&RconConfig::new(port, "secret")).await;
        assert_eq!(tps, Some(20.0));
        handle.await.unwrap();
        assert_eq!(
            *received.lock().await,
            vec!["tps".to_string(), "tick query".to_string()]
        );
    }

    #[tokio::test]
    async fn returns_none_when_both_queries_fail() {
        let (port, received, handle) = start_mock(vec![
            "Unknown command".to_string(),
            "Unknown command".to_string(),
        ])
        .await;
        assert_eq!(query_tps(&RconConfig::new(port, "secret")).await, None);
        handle.await.unwrap();
        assert_eq!(
            *received.lock().await,
            vec!["tps".to_string(), "tick query".to_string()]
        );
    }

    #[tokio::test]
    async fn ignores_auth_failure_and_timeout() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let (mut reader, mut writer) = stream.into_split();
            let auth = read_packet(&mut reader).await.unwrap();
            writer
                .write_all(&packet(-1, RCON_PACKET_TYPE_AUTH_RESPONSE, ""))
                .await
                .unwrap();
            assert_eq!(auth.body, "secret");
        });
        assert_eq!(query_tps(&RconConfig::new(port, "secret")).await, None);
        handle.await.unwrap();

        let silent = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let silent_port = silent.local_addr().unwrap().port();
        let silent_handle = tokio::spawn(async move {
            let (_stream, _) = silent.accept().await.unwrap();
            tokio::time::sleep(Duration::from_millis(700)).await;
        });
        assert_eq!(
            query_tps(&RconConfig::new(silent_port, "secret")).await,
            None
        );
        silent_handle.abort();
    }
}
