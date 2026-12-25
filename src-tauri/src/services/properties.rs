use crate::models::{BeebError, SimpleServerProperties};
use crate::services::write_bytes_atomic;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

const PROPERTY_WHITESPACE: [char; 3] = [' ', '\t', '\u{000C}'];
const GAMEMODES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];
const DIFFICULTIES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];

#[derive(Debug, Clone)]
struct PropertyEntry {
    leading: String,
    key: String,
    value: String,
    raw: String,
    terminator: String,
}

impl PropertyEntry {
    fn rewrite(&mut self, value: &str) {
        self.raw = format!(
            "{}{}={}{}",
            self.leading,
            escape_property(&self.key, true),
            escape_property(value, false),
            self.terminator
        );
        self.value = value.to_string();
    }
}

#[derive(Debug, Clone)]
enum PropertyLine {
    Entry(PropertyEntry),
    Raw(String),
}

impl PropertyLine {
    fn raw(&self) -> &str {
        match self {
            Self::Entry(entry) => &entry.raw,
            Self::Raw(raw) => raw,
        }
    }

    fn raw_mut(&mut self) -> &mut String {
        match self {
            Self::Entry(entry) => &mut entry.raw,
            Self::Raw(raw) => raw,
        }
    }
}

#[derive(Debug, Clone)]
struct PropertyDocument {
    lines: Vec<PropertyLine>,
    newline: String,
}

impl PropertyDocument {
    fn parse(text: &str) -> Self {
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" }.to_string();
        let physical = physical_lines(text);
        let mut lines = Vec::new();
        let mut index = 0;

        while index < physical.len() {
            let first = physical[index];
            let (first_content, first_terminator) = split_terminator(first);
            let trimmed = first_content.trim_start_matches(PROPERTY_WHITESPACE);
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
                lines.push(PropertyLine::Raw(first.to_string()));
                index += 1;
                continue;
            }

            let mut raw = first.to_string();
            let mut logical = first_content.to_string();
            let mut terminator = first_terminator.to_string();
            let mut continues = has_continuation(first_content);
            index += 1;

            while continues && index < physical.len() {
                let next = physical[index];
                let (next_content, next_terminator) = split_terminator(next);
                raw.push_str(next);
                logical.pop();
                logical.push_str(next_content.trim_start_matches(PROPERTY_WHITESPACE));
                terminator = next_terminator.to_string();
                continues = has_continuation(next_content);
                index += 1;
            }

            let leading_len = logical.len() - logical.trim_start_matches(PROPERTY_WHITESPACE).len();
            let leading = logical[..leading_len].to_string();
            let (key, value) = parse_entry(&logical[leading_len..]);
            lines.push(PropertyLine::Entry(PropertyEntry {
                leading,
                key,
                value,
                raw,
                terminator,
            }));
        }

        Self { lines, newline }
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.lines.iter().rev().find_map(|line| match line {
            PropertyLine::Entry(entry) if entry.key == key => Some(entry.value.as_str()),
            _ => None,
        })
    }

    fn set(&mut self, key: &str, value: &str) {
        if let Some(entry) = self.lines.iter_mut().rev().find_map(|line| match line {
            PropertyLine::Entry(entry) if entry.key == key => Some(entry),
            _ => None,
        }) {
            entry.rewrite(value);
            return;
        }

        let newline = self.newline.clone();
        if let Some(last) = self.lines.last_mut() {
            if !last.raw().ends_with('\n') {
                last.raw_mut().push_str(&newline);
            }
        }
        self.lines.push(PropertyLine::Entry(PropertyEntry {
            leading: String::new(),
            key: key.to_string(),
            value: value.to_string(),
            raw: format!(
                "{}={}{}",
                escape_property(key, true),
                escape_property(value, false),
                newline
            ),
            terminator: newline,
        }));
    }

    fn render(&self) -> String {
        let mut output = String::new();
        for line in &self.lines {
            output.push_str(line.raw());
        }
        output
    }
}

fn physical_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (index, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            lines.push(&text[start..=index]);
            start = index + 1;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

fn split_terminator(line: &str) -> (&str, &str) {
    if let Some(content) = line.strip_suffix("\r\n") {
        (content, &line[content.len()..])
    } else if let Some(content) = line.strip_suffix('\n') {
        (content, &line[content.len()..])
    } else if let Some(content) = line.strip_suffix('\r') {
        (content, &line[content.len()..])
    } else {
        (line, "")
    }
}

fn has_continuation(content: &str) -> bool {
    content
        .bytes()
        .rev()
        .take_while(|byte| *byte == b'\\')
        .count()
        % 2
        == 1
}

fn parse_entry(content: &str) -> (String, String) {
    let mut escaped = false;
    let mut separator = None;
    for (index, ch) in content.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '=' || ch == ':' || PROPERTY_WHITESPACE.contains(&ch) {
            separator = Some((index, ch));
            break;
        }
    }

    let (key_raw, value_raw) = match separator {
        None => (content, ""),
        Some((index, ch)) => {
            let key = &content[..index];
            let mut rest = &content[index + ch.len_utf8()..];
            if PROPERTY_WHITESPACE.contains(&ch) {
                rest = rest.trim_start_matches(PROPERTY_WHITESPACE);
                if let Some(after) = rest.strip_prefix('=').or_else(|| rest.strip_prefix(':')) {
                    rest = after;
                }
            }
            rest = rest.trim_start_matches(PROPERTY_WHITESPACE);
            (key, rest)
        }
    };

    (unescape_property(key_raw), unescape_property(value_raw))
}

fn unescape_property(value: &str) -> String {
    let mut unescaped = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            unescaped.push(ch);
            continue;
        }
        match chars.next() {
            None => {}
            Some('t') => unescaped.push('\t'),
            Some('n') => unescaped.push('\n'),
            Some('r') => unescaped.push('\r'),
            Some('f') => unescaped.push('\u{000C}'),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                let decoded = (hex.len() == 4)
                    .then(|| u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32))
                    .flatten();
                if let Some(decoded) = decoded {
                    unescaped.push(decoded);
                } else {
                    unescaped.push('u');
                    unescaped.push_str(&hex);
                }
            }
            Some(other) => unescaped.push(other),
        }
    }
    unescaped
}

fn escape_property(value: &str, is_key: bool) -> String {
    let mut escaped = String::with_capacity(value.len());
    for (index, ch) in value.chars().enumerate() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            '\u{000C}' => escaped.push_str("\\f"),
            ' ' if index == 0 => escaped.push_str("\\ "),
            '=' | ':' | '#' | '!' if is_key => {
                escaped.push('\\');
                escaped.push(ch);
            }
            _ => escaped.push(ch),
        }
    }
    escaped
}

pub(crate) fn parse_property_map(text: &str) -> HashMap<String, String> {
    let document = PropertyDocument::parse(text);
    let mut properties = HashMap::new();
    for line in document.lines {
        if let PropertyLine::Entry(entry) = line {
            properties.insert(entry.key, entry.value);
        }
    }
    properties
}

pub(crate) fn read_property_map(path: &Path) -> HashMap<String, String> {
    fs::read(path)
        .map(|bytes| parse_property_map(&String::from_utf8_lossy(&bytes)))
        .unwrap_or_default()
}

fn read_document(path: &Path) -> Result<PropertyDocument, BeebError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(PropertyDocument::parse(&text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(PropertyDocument::parse("")),
        Err(error) if error.kind() == io::ErrorKind::InvalidData => Err(invalid_input(format!(
            "{} is not valid UTF-8.",
            path.display()
        ))),
        Err(error) => Err(BeebError::Io {
            message: format!("Failed to read {}: {error}", path.display()),
        }),
    }
}

pub(crate) fn validate_level_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.trim() != name {
        return Err("level-name must be a non-empty name without surrounding spaces.".to_string());
    }
    if name == "." || name == ".." {
        return Err("level-name cannot be '.' or '..'.".to_string());
    }
    if name.chars().any(|ch| {
        ch.is_control() || matches!(ch, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*')
    }) {
        return Err("level-name must be a single folder name without path separators or reserved characters.".to_string());
    }
    Ok(())
}

pub fn get_simple_properties(path: &Path) -> Result<SimpleServerProperties, BeebError> {
    let document = read_document(path)?;
    let defaults = SimpleServerProperties::default();

    let motd = document.get("motd").unwrap_or(&defaults.motd).to_string();
    let server_port =
        numeric_property(&document, "server-port", defaults.server_port, 1..=u16::MAX)
            .unwrap_or(defaults.server_port);
    let max_players =
        numeric_property(&document, "max-players", defaults.max_players, 1..=u32::MAX)
            .unwrap_or(defaults.max_players);
    let view_distance =
        numeric_property(&document, "view-distance", defaults.view_distance, 3..=32)
            .unwrap_or(defaults.view_distance);
    let rcon_port = numeric_property(&document, "rcon.port", defaults.rcon_port, 1..=u16::MAX)
        .unwrap_or(defaults.rcon_port);
    let gamemode = enum_property(&document, "gamemode", &GAMEMODES, &defaults.gamemode);
    let difficulty = enum_property(&document, "difficulty", &DIFFICULTIES, &defaults.difficulty);
    let level_name = document
        .get("level-name")
        .map(str::trim)
        .filter(|value| validate_level_name(value).is_ok())
        .unwrap_or(&defaults.level_name)
        .to_string();

    Ok(SimpleServerProperties {
        motd,
        server_port,
        max_players,
        gamemode,
        difficulty,
        view_distance,
        level_seed: document.get("level-seed").unwrap_or("").to_string(),
        white_list: bool_property(&document, "white-list", defaults.white_list),
        online_mode: bool_property(&document, "online-mode", defaults.online_mode),
        pvp: bool_property(&document, "pvp", defaults.pvp),
        enable_command_block: bool_property(
            &document,
            "enable-command-block",
            defaults.enable_command_block,
        ),
        level_name,
        enable_rcon: bool_property(&document, "enable-rcon", defaults.enable_rcon),
        rcon_port,
    })
}

pub fn save_simple_properties(
    path: &Path,
    properties: &SimpleServerProperties,
) -> Result<SimpleServerProperties, BeebError> {
    validate_simple_properties(properties)?;
    let mut document = read_document(path)?;
    let values = [
        ("motd", properties.motd.clone()),
        ("server-port", properties.server_port.to_string()),
        ("max-players", properties.max_players.to_string()),
        ("gamemode", properties.gamemode.clone()),
        ("difficulty", properties.difficulty.clone()),
        ("view-distance", properties.view_distance.to_string()),
        ("level-seed", properties.level_seed.clone()),
        ("white-list", properties.white_list.to_string()),
        ("online-mode", properties.online_mode.to_string()),
        ("pvp", properties.pvp.to_string()),
        (
            "enable-command-block",
            properties.enable_command_block.to_string(),
        ),
        ("level-name", properties.level_name.clone()),
        ("enable-rcon", properties.enable_rcon.to_string()),
        ("rcon.port", properties.rcon_port.to_string()),
    ];
    for (key, value) in values {
        document.set(key, &value);
    }
    write_bytes_atomic(path, document.render().as_bytes())?;
    Ok(properties.clone())
}

fn validate_simple_properties(properties: &SimpleServerProperties) -> Result<(), BeebError> {
    if properties.server_port == 0 || properties.rcon_port == 0 {
        return Err(invalid_input("Ports must be between 1 and 65535."));
    }
    if properties.max_players == 0 {
        return Err(invalid_input("Max players must be at least 1."));
    }
    if !(3..=32).contains(&properties.view_distance) {
        return Err(invalid_input("View distance must be between 3 and 32."));
    }
    if !GAMEMODES.contains(&properties.gamemode.as_str()) {
        return Err(invalid_input(
            "Gamemode must be survival, creative, adventure, or spectator.",
        ));
    }
    if !DIFFICULTIES.contains(&properties.difficulty.as_str()) {
        return Err(invalid_input(
            "Difficulty must be peaceful, easy, normal, or hard.",
        ));
    }
    validate_level_name(&properties.level_name).map_err(invalid_input)?;
    if properties.motd.contains('\0') {
        return Err(invalid_input("MOTD cannot contain NUL characters."));
    }
    Ok(())
}

pub fn get_raw_properties(path: &Path) -> Result<String, BeebError> {
    match fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|_| {
            invalid_input(format!(
                "{} is not valid UTF-8 and cannot be edited as raw text.",
                path.display()
            ))
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(BeebError::Io {
            message: format!("Failed to read {}: {error}", path.display()),
        }),
    }
}

pub fn save_raw_properties(path: &Path, content: &str) -> Result<(), BeebError> {
    write_bytes_atomic(path, content.as_bytes())
}

fn bool_property(document: &PropertyDocument, key: &str, default: bool) -> bool {
    match document.get(key).map(str::trim) {
        Some(value) if value.eq_ignore_ascii_case("true") => true,
        Some(value) if value.eq_ignore_ascii_case("false") => false,
        _ => default,
    }
}

fn numeric_property<T>(
    document: &PropertyDocument,
    key: &str,
    _default: T,
    range: std::ops::RangeInclusive<T>,
) -> Option<T>
where
    T: Copy + PartialOrd + std::str::FromStr,
{
    let value = document.get(key)?.trim().parse::<T>().ok()?;
    range.contains(&value).then_some(value)
}

fn enum_property(
    document: &PropertyDocument,
    key: &str,
    allowed: &[&str],
    default: &str,
) -> String {
    let value = document.get(key).map(str::trim).unwrap_or_default();
    allowed
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(value))
        .map(|candidate| (*candidate).to_string())
        .unwrap_or_else(|| default.to_string())
}

fn invalid_input(message: impl Into<String>) -> BeebError {
    BeebError::InvalidInput {
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::TempDir;

    fn write_properties(temp: &TempDir, text: &str) -> std::path::PathBuf {
        let path = temp.path().join("server.properties");
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn preserves_comments_blanks_unknown_keys_and_line_endings() {
        let temp = TempDir::new();
        let original = "#Header\r\n\r\nunknown-key=keep me\r\nlevel-type=minecraft\\:normal\r\n#tail\r\nserver-port=25565\r\n";
        let path = write_properties(&temp, original);
        let mut properties = get_simple_properties(&path).unwrap();
        properties.motd = "Hello\nWorld".to_string();
        properties.server_port = 25570;
        properties.white_list = true;
        save_simple_properties(&path, &properties).unwrap();

        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.starts_with("#Header\r\n\r\nunknown-key=keep me\r\n"));
        assert!(saved.contains("level-type=minecraft\\:normal\r\n"));
        assert!(saved.contains("#tail\r\n"));
        assert!(saved.contains("server-port=25570\r\n"));
        assert!(saved.contains("motd=Hello\\nWorld\r\n"));
        assert!(saved.contains("white-list=true\r\n"));
        assert!(saved.ends_with("\r\n"));
        let parsed = get_simple_properties(&path).unwrap();
        assert_eq!(parsed.motd, "Hello\nWorld");
        assert_eq!(parsed.server_port, 25570);
        assert!(parsed.white_list);
    }

    #[test]
    fn reads_escapes_defaults_and_handles_duplicates_last_wins() {
        let temp = TempDir::new();
        let path = write_properties(
            &temp,
            "#comment\n! comment\nlevel-type=minecraft\\:normal\nempty=\nspaced = value with space\ncolon:value\nunicode=\\u0041\\n\nserver-port=1\nserver-port=25566\nmotd=First\nmotd=Second\n",
        );
        let properties = get_simple_properties(&path).unwrap();
        assert_eq!(properties.server_port, 25566);
        assert_eq!(properties.motd, "Second");
        assert_eq!(properties.max_players, 20);
        assert_eq!(properties.view_distance, 10);

        let saved = fs::read_to_string(&path).unwrap();
        let document = PropertyDocument::parse(&saved);
        assert_eq!(document.get("level-type"), Some("minecraft:normal"));
        assert_eq!(document.get("empty"), Some(""));
        assert_eq!(document.get("spaced"), Some("value with space"));
        assert_eq!(document.get("colon"), Some("value"));
        assert_eq!(document.get("unicode"), Some("A\n"));
        assert_eq!(saved.matches("server-port=").count(), 2);

        let mut edited = properties;
        edited.server_port = 25567;
        save_simple_properties(&path, &edited).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("server-port=1\n"));
        assert!(saved.contains("server-port=25567\n"));
    }

    #[test]
    fn handles_continuations_and_appends_missing_keys() {
        let temp = TempDir::new();
        let path = write_properties(
            &temp,
            "#comment\nmotd=Hello \\\n    World\nserver-port=25565",
        );
        let mut properties = get_simple_properties(&path).unwrap();
        assert_eq!(properties.motd, "Hello World");
        properties.motd = "Plain".to_string();
        save_simple_properties(&path, &properties).unwrap();

        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("motd=Plain\n"));
        assert!(saved.contains("\nmax-players=20\n"));
        assert!(get_simple_properties(&path).unwrap().level_name == "world");
    }

    #[test]
    fn validates_typed_values_and_raw_text() {
        let temp = TempDir::new();
        let path = temp.path().join("server.properties");
        let mut properties = get_simple_properties(&path).unwrap();
        assert_eq!(properties, SimpleServerProperties::default());

        properties.server_port = 0;
        assert!(matches!(
            save_simple_properties(&path, &properties),
            Err(BeebError::InvalidInput { .. })
        ));
        properties.server_port = 25565;
        properties.level_name = "../escape".to_string();
        assert!(matches!(
            save_simple_properties(&path, &properties),
            Err(BeebError::InvalidInput { .. })
        ));

        let raw = "# raw\r\nmotd=Raw value\r\n";
        save_raw_properties(&path, raw).unwrap();
        assert_eq!(get_raw_properties(&path).unwrap(), raw);
        fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(matches!(
            get_raw_properties(&path),
            Err(BeebError::InvalidInput { .. })
        ));
    }
}
