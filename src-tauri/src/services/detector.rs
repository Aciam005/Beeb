use crate::models::{BeebError, DetectedServerInfo, LaunchTarget, ServerLoader};
use crate::services::canonical_display_path;
use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
use zip::ZipArchive;

const MAX_METADATA_BYTES: u64 = 512 * 1024;
const MAX_SCRIPT_BYTES: u64 = 256 * 1024;

struct Detection {
    root_dir: PathBuf,
    launch_target: LaunchTarget,
    loader: ServerLoader,
    mc_version: Option<String>,
}

pub fn detect_server(path: &Path) -> Result<DetectedServerInfo, BeebError> {
    let file_path = canonical_display_path(path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            BeebError::PathNotFound {
                path: path.display().to_string(),
            }
        } else {
            BeebError::Io {
                message: format!("Failed to resolve {}: {error}", path.display()),
            }
        }
    })?;
    if !file_path.is_file() {
        return Err(BeebError::InvalidInput {
            message: format!("Launch target is not a file: {}", file_path.display()),
        });
    }

    let file_name = file_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    let extension = file_path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    let detection = if extension == "jar" {
        detect_jar(&file_path)?
    } else if file_name.eq_ignore_ascii_case("win_args.txt")
        || file_name.eq_ignore_ascii_case("unix_args.txt")
    {
        detect_args_file(&file_path)?
    } else if extension == "bat" || extension == "sh" {
        detect_script(&file_path)?
    } else {
        return Err(BeebError::UnsupportedLaunchFile {
            path: file_path.display().to_string(),
        });
    };

    let properties = read_properties_file(&detection.root_dir.join("server.properties"));
    let eula = read_properties_file(&detection.root_dir.join("eula.txt"));
    let eula_accepted = eula
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("eula"))
        .is_some_and(|(_, value)| value.trim().eq_ignore_ascii_case("true"));
    let server_port = properties
        .get("server-port")
        .and_then(|value| value.trim().parse::<u16>().ok())
        .filter(|port| *port > 0)
        .unwrap_or(25565);
    let max_players = properties
        .get("max-players")
        .and_then(|value| value.trim().parse::<u32>().ok())
        .unwrap_or(20);
    let level_name = properties
        .get("level-name")
        .filter(|value| !value.is_empty())
        .cloned()
        .unwrap_or_else(|| "world".to_string());
    let suggested_name = detection
        .root_dir
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| "Minecraft Server".to_string());

    Ok(DetectedServerInfo {
        root_dir: detection.root_dir.clone(),
        has_mods_dir: detection.root_dir.join("mods").is_dir(),
        has_plugins_dir: detection.root_dir.join("plugins").is_dir(),
        eula_accepted,
        server_port,
        max_players,
        level_name,
        suggested_name,
        launch_target: detection.launch_target,
        loader: detection.loader,
        mc_version: detection.mc_version,
    })
}

fn parent_root(file_path: &Path) -> PathBuf {
    file_path
        .parent()
        .map(|parent| canonical_display_path(parent).unwrap_or_else(|_| parent.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn detect_jar(jar_path: &Path) -> Result<Detection, BeebError> {
    let archive_error = |error: zip::result::ZipError| BeebError::InvalidArchive {
        path: jar_path.display().to_string(),
        message: error.to_string(),
    };
    let file = File::open(jar_path)?;
    let mut archive = ZipArchive::new(file).map_err(archive_error)?;

    let mut names = HashSet::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(archive_error)?;
        names.insert(entry.name().map_err(archive_error)?.into_owned());
    }

    let manifest = read_zip_text(&mut archive, "META-INF/MANIFEST.MF");
    let main_class = manifest.as_deref().and_then(parse_manifest_main_class);
    let main_class_lower = main_class
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let install_properties = read_zip_text(&mut archive, "install.properties")
        .map(|text| parse_java_properties(&text))
        .unwrap_or_default();
    let versions_list = read_zip_text(&mut archive, "META-INF/versions.list");

    let has_quilt_metadata = names.contains("quilt.mod.json");
    let has_fabric_metadata = names.contains("fabric.mod.json");
    let has_quilt_classes = names
        .iter()
        .any(|name| name.starts_with("org/quiltmc/loader/"));
    let has_fabric_classes = names.iter().any(|name| {
        name.starts_with("net/fabricmc/loader/")
            || name == "net/fabricmc/installer/ServerLauncher.class"
    });
    let has_purpur_marker = main_class_lower.contains("purpur")
        || names
            .iter()
            .any(|name| name.to_ascii_lowercase().contains("purpur"))
        || versions_list
            .as_deref()
            .is_some_and(|text| text.to_ascii_lowercase().contains("purpur"));
    let has_paperclip_marker = main_class_lower.contains("paperclip")
        || names.contains("paperclip.json")
        || names.contains("patch.properties")
        || names
            .iter()
            .any(|name| name.starts_with("io/papermc/paperclip/"));

    let loader = if has_quilt_metadata || main_class_lower.contains("quiltmc") || has_quilt_classes
    {
        ServerLoader::Quilt
    } else if has_fabric_metadata
        || main_class_lower.starts_with("net.fabricmc.")
        || has_fabric_classes
        || install_properties.contains_key("fabric-loader-version")
    {
        ServerLoader::Fabric
    } else if has_purpur_marker {
        ServerLoader::Purpur
    } else if has_paperclip_marker {
        ServerLoader::Paper
    } else if main_class_lower == "com.velocitypowered.proxy.velocity"
        || names.contains("com/velocitypowered/proxy/Velocity.class")
    {
        ServerLoader::Velocity
    } else if main_class_lower == "net.md_5.bungee.bungeecord"
        || names.contains("net/md_5/bungee/BungeeCord.class")
    {
        ServerLoader::BungeeCord
    } else if main_class_lower == "org.bukkit.craftbukkit.main"
        || names.contains("org/bukkit/craftbukkit/Main.class")
    {
        ServerLoader::Spigot
    } else if matches!(
        main_class_lower.as_str(),
        "net.minecraft.server.main" | "net.minecraft.server.dedicated.dedicatedserver"
    ) || names.contains("net/minecraft/server/Main.class")
    {
        ServerLoader::Vanilla
    } else {
        ServerLoader::Custom
    };

    let mut mc_version =
        read_zip_text(&mut archive, "version.json").and_then(|text| parse_version_json(&text));
    if mc_version.is_none() {
        mc_version = install_properties
            .get("game-version")
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
    }
    if mc_version.is_none() {
        mc_version = match loader {
            ServerLoader::Fabric => read_zip_text(&mut archive, "fabric.mod.json")
                .and_then(|text| fabric_mc_version(&text)),
            ServerLoader::Quilt => read_zip_text(&mut archive, "quilt.mod.json")
                .and_then(|text| quilt_mc_version(&text)),
            ServerLoader::Paper | ServerLoader::Purpur => {
                read_zip_text(&mut archive, "patch.properties")
                    .and_then(|text| patch_properties_version(&text))
                    .or_else(|| {
                        read_zip_text(&mut archive, "paperclip.json")
                            .and_then(|text| paperclip_version(&text))
                    })
            }
            _ => None,
        };
    }

    Ok(Detection {
        root_dir: parent_root(jar_path),
        launch_target: LaunchTarget::Jar {
            jar_path: jar_path.to_path_buf(),
        },
        loader,
        mc_version,
    })
}

fn read_zip_text(archive: &mut ZipArchive<File>, name: &str) -> Option<String> {
    let entry = archive.by_name(name).ok()?;
    if entry.size() > MAX_METADATA_BYTES {
        return None;
    }
    let mut text = String::new();
    entry
        .take(MAX_METADATA_BYTES + 1)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() as u64 > MAX_METADATA_BYTES {
        return None;
    }
    Some(text)
}

fn parse_manifest_main_class(text: &str) -> Option<String> {
    let mut attributes: Vec<String> = Vec::new();
    for line in text.lines() {
        if let Some(continuation) = line.strip_prefix(' ') {
            if let Some(last) = attributes.last_mut() {
                last.push_str(continuation);
            }
        } else {
            attributes.push(line.to_string());
        }
    }
    for attribute in attributes {
        if let Some((key, value)) = attribute.split_once(':') {
            if key.eq_ignore_ascii_case("Main-Class") {
                let value = value.trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
    }
    None
}

fn parse_version_json(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    ["id", "name"].iter().find_map(|key| {
        value
            .get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    })
}

fn patch_properties_version(text: &str) -> Option<String> {
    parse_java_properties(text)
        .remove("version")
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn paperclip_version(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    ["minecraftVersion", "version", "minecraft_version"]
        .iter()
        .find_map(|key| {
            value
                .get(*key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        })
}

fn fabric_mc_version(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    let dependency = value.get("depends")?.get("minecraft")?;
    match dependency {
        Value::String(version) => exact_mc_version(version),
        Value::Array(versions) => versions
            .iter()
            .filter_map(Value::as_str)
            .find_map(exact_mc_version),
        _ => None,
    }
}

fn quilt_mc_version(text: &str) -> Option<String> {
    let value: Value = serde_json::from_str(text).ok()?;
    for dependency in value.get("depends")?.as_array()? {
        if dependency.get("id").and_then(Value::as_str) != Some("minecraft") {
            continue;
        }
        match dependency.get("versions")? {
            Value::String(version) => {
                if let Some(exact) = exact_mc_version(version) {
                    return Some(exact);
                }
            }
            Value::Array(versions) => {
                if let Some(exact) = versions
                    .iter()
                    .filter_map(Value::as_str)
                    .find_map(exact_mc_version)
                {
                    return Some(exact);
                }
            }
            _ => {}
        }
    }
    None
}

fn exact_mc_version(version: &str) -> Option<String> {
    let version = version.trim();
    let version = version.strip_prefix('=').unwrap_or(version);
    let base = version.split(['-', '+']).next().unwrap_or(version);
    let parts: Vec<&str> = base.split('.').collect();
    let numeric = (2..=3).contains(&parts.len())
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()));
    numeric.then(|| version.to_string())
}

fn detect_args_file(file_path: &Path) -> Result<Detection, BeebError> {
    let components: Vec<Component<'_>> = file_path.components().collect();
    let Some((libraries_index, loader, mc_version)) = args_path_info(&components) else {
        return Err(BeebError::InvalidInput {
            message: format!(
                "Unrecognized Forge/NeoForge args file path: {}",
                file_path.display()
            ),
        });
    };
    if libraries_index == 0 {
        return Err(BeebError::InvalidInput {
            message: format!("Could not locate server root above {}", file_path.display()),
        });
    }
    let root_raw: PathBuf = components[..libraries_index]
        .iter()
        .map(|component| component.as_os_str())
        .collect();
    if !root_raw.is_dir() {
        return Err(BeebError::InvalidInput {
            message: format!("Could not locate server root above {}", file_path.display()),
        });
    }
    let root_dir = canonical_display_path(&root_raw)?;

    Ok(Detection {
        root_dir,
        launch_target: LaunchTarget::ForgeArgsFile {
            args_file: file_path.to_path_buf(),
        },
        loader,
        mc_version,
    })
}

fn args_path_info(components: &[Component<'_>]) -> Option<(usize, ServerLoader, Option<String>)> {
    let libraries_index = components.windows(3).rposition(|window| {
        component_text(&window[0]).is_some_and(|text| text.eq_ignore_ascii_case("libraries"))
            && component_text(&window[1]).is_some_and(|text| text.eq_ignore_ascii_case("net"))
            && component_text(&window[2]).is_some_and(|text| {
                text.eq_ignore_ascii_case("minecraftforge")
                    || text.eq_ignore_ascii_case("neoforged")
            })
    })?;
    if components.len() != libraries_index + 6 {
        return None;
    }
    let group = component_text(&components[libraries_index + 2])?;
    let artifact = component_text(&components[libraries_index + 3])?;
    let version = component_text(&components[libraries_index + 4])?;
    let file_name = component_text(&components[libraries_index + 5])?;
    if !file_name.eq_ignore_ascii_case("win_args.txt")
        && !file_name.eq_ignore_ascii_case("unix_args.txt")
    {
        return None;
    }

    let (loader, mc_version) = if group.eq_ignore_ascii_case("minecraftforge")
        && artifact.eq_ignore_ascii_case("forge")
    {
        (ServerLoader::Forge, forge_mc_version(version))
    } else if group.eq_ignore_ascii_case("neoforged") && artifact.eq_ignore_ascii_case("neoforge") {
        (ServerLoader::NeoForge, neoforge_mc_version(version))
    } else if group.eq_ignore_ascii_case("neoforged") && artifact.eq_ignore_ascii_case("forge") {
        (ServerLoader::NeoForge, forge_mc_version(version))
    } else {
        return None;
    };
    Some((libraries_index, loader, mc_version))
}

fn component_text<'a>(component: &'a Component<'_>) -> Option<&'a str> {
    match component {
        Component::Normal(text) => text.to_str(),
        _ => None,
    }
}

fn forge_mc_version(version: &str) -> Option<String> {
    let (minecraft, forge_version) = version.split_once('-')?;
    if minecraft.starts_with("1.")
        && forge_version
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_digit())
    {
        Some(minecraft.to_string())
    } else {
        None
    }
}

fn neoforge_mc_version(version: &str) -> Option<String> {
    if version.starts_with("1.") {
        return forge_mc_version(version);
    }
    let mut parts = version.split('.');
    let first: u32 = parts.next()?.parse().ok()?;
    let second: u32 = parts.next()?.parse().ok()?;
    if first == 20 {
        Some(format!("1.20.{second}"))
    } else if first > 20 {
        if second == 0 {
            Some(format!("1.{first}"))
        } else {
            Some(format!("1.{first}.{second}"))
        }
    } else {
        None
    }
}

fn detect_script(script_path: &Path) -> Result<Detection, BeebError> {
    let root_dir = parent_root(script_path);
    let script_text = read_script_text(script_path).unwrap_or_default();
    let regex = script_args_regex();
    for captures in regex.captures_iter(&script_text) {
        let Some(reference) = captures.get(1) else {
            continue;
        };
        let Some(relative) = safe_relative_path(reference.as_str()) else {
            continue;
        };
        let candidate = root_dir.join(&relative);
        if !candidate.is_file() {
            continue;
        }
        let Some((_, loader, mc_version)) =
            args_path_info(&relative.components().collect::<Vec<_>>())
        else {
            continue;
        };
        let args_file = canonical_display_path(&candidate).unwrap_or(candidate);
        return Ok(Detection {
            root_dir,
            launch_target: LaunchTarget::ForgeArgsFile { args_file },
            loader,
            mc_version,
        });
    }

    Ok(Detection {
        root_dir,
        launch_target: LaunchTarget::CustomScript {
            script_path: script_path.to_path_buf(),
        },
        loader: ServerLoader::Custom,
        mc_version: None,
    })
}

fn script_args_regex() -> &'static Regex {
    static SCRIPT_ARGS_RE: OnceLock<Regex> = OnceLock::new();
    SCRIPT_ARGS_RE.get_or_init(|| {
        Regex::new(r#"(?i)@["']?(libraries[/\\]net[/\\](?:minecraftforge|neoforged)[/\\][^\s"']+?[/\\](?:win_args|unix_args)\.txt)"#)
            .expect("valid script args regex")
    })
}

fn read_script_text(path: &Path) -> std::io::Result<String> {
    let file = File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_SCRIPT_BYTES).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn safe_relative_path(reference: &str) -> Option<PathBuf> {
    let mut relative = PathBuf::new();
    for part in reference.split(['/', '\\']) {
        if part.is_empty() {
            continue;
        }
        if part == "." || part == ".." {
            return None;
        }
        relative.push(part);
    }
    (!relative.as_os_str().is_empty()).then_some(relative)
}

pub(crate) fn read_properties_file(path: &Path) -> HashMap<String, String> {
    fs::read(path)
        .map(|bytes| parse_java_properties(&String::from_utf8_lossy(&bytes)))
        .unwrap_or_default()
}

fn parse_java_properties(text: &str) -> HashMap<String, String> {
    let mut properties = HashMap::new();
    for raw_line in text.lines() {
        let line = raw_line.trim_start_matches([' ', '\t', '\u{000C}']);
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        if let Some((key, value)) = split_property_line(line) {
            properties.insert(unescape_property(&key), unescape_property(&value));
        }
    }
    properties
}

fn split_property_line(line: &str) -> Option<(String, String)> {
    const WHITESPACE: [char; 3] = [' ', '\t', '\u{000C}'];
    let mut escaped = false;
    let mut separator = None;
    for (index, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '=' || ch == ':' || WHITESPACE.contains(&ch) {
            separator = Some((index, ch));
            break;
        }
    }
    let (key, rest, separator) = match separator {
        Some((index, ch)) => (&line[..index], &line[index + ch.len_utf8()..], Some(ch)),
        None => (line, "", None),
    };
    let key = key.trim_end_matches(WHITESPACE);
    if key.is_empty() {
        return None;
    }
    let value = match separator {
        Some('=') | Some(':') | None => rest.trim_start_matches(WHITESPACE),
        Some(_) => {
            let after_whitespace = rest.trim_start_matches(WHITESPACE);
            after_whitespace
                .strip_prefix('=')
                .or_else(|| after_whitespace.strip_prefix(':'))
                .map_or(after_whitespace, |after| {
                    after.trim_start_matches(WHITESPACE)
                })
        }
    };
    Some((key.to_string(), value.to_string()))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::{path_key, TempDir};
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn write_text(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn write_jar(path: &Path, entries: &[(&str, &str)]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let file = File::create(path).unwrap();
        let mut zip = ZipWriter::new(file);
        for (name, content) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    fn server_dir(temp: &TempDir, name: &str) -> PathBuf {
        let dir = temp.path().join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn detects_vanilla_jar_and_realistic_server_properties() {
        let temp = TempDir::new();
        let root = server_dir(&temp, "my-server");
        let jar = root.join("server.jar");
        write_jar(
            &jar,
            &[
                (
                    "META-INF/MANIFEST.MF",
                    "Manifest-Version: 1.0\nMain-Class: net.minecraft.server.Main\n",
                ),
                ("version.json", r#"{"id":"1.21.4","name":"1.21.4"}"#),
            ],
        );
        let properties = concat!(
            "#Minecraft server properties\n",
            "#Fri Dec 25 20:56:15 EET 2026\n",
            "bug-report-link=\n",
            "enable-rcon=false\n",
            "level-name=My\\:World\n",
            "level-type=minecraft\\:normal\n",
            "management-server-secret=not-for-detection\n",
            "max-players=30\n",
            "query.port=25565\n",
            "rcon.password=\n",
            "server-port=25570\n",
            "white-list=true\n",
        );
        write_text(&root.join("server.properties"), properties);
        write_text(&root.join("eula.txt"), "#Generated\neula=true\n");

        let info = detect_server(&jar).unwrap();
        assert_eq!(info.loader, ServerLoader::Vanilla);
        assert_eq!(info.mc_version.as_deref(), Some("1.21.4"));
        assert_eq!(path_key(&info.root_dir), path_key(&root));
        assert_eq!(
            info.launch_target,
            LaunchTarget::Jar {
                jar_path: canonical_display_path(&jar).unwrap()
            }
        );
        assert!(info.eula_accepted);
        assert_eq!(info.server_port, 25570);
        assert_eq!(info.max_players, 30);
        assert_eq!(info.level_name, "My:World");
        assert_eq!(info.suggested_name, "my-server");
        assert!(!info.has_mods_dir);
        assert!(!info.has_plugins_dir);
        assert_eq!(
            fs::read_to_string(root.join("server.properties")).unwrap(),
            properties
        );
    }

    #[test]
    fn uses_vanilla_defaults_when_sidecars_are_missing() {
        let temp = TempDir::new();
        let root = server_dir(&temp, "bare");
        let jar = root.join("server.jar");
        write_jar(
            &jar,
            &[(
                "META-INF/MANIFEST.MF",
                "Main-Class: net.minecraft.server.Main\n",
            )],
        );
        fs::create_dir_all(root.join("mods")).unwrap();
        fs::create_dir_all(root.join("plugins")).unwrap();

        let info = detect_server(&jar).unwrap();
        assert_eq!(info.loader, ServerLoader::Vanilla);
        assert_eq!(info.mc_version, None);
        assert!(!info.eula_accepted);
        assert_eq!(info.server_port, 25565);
        assert_eq!(info.max_players, 20);
        assert_eq!(info.level_name, "world");
        assert!(info.has_mods_dir);
        assert!(info.has_plugins_dir);
    }

    #[test]
    fn detects_paper_and_purpur_jars() {
        let temp = TempDir::new();
        let root = server_dir(&temp, "paper");
        let paper = root.join("paper.jar");
        write_jar(
            &paper,
            &[
                (
                    "META-INF/MANIFEST.MF",
                    "Main-Class: io.papermc.paperclip.Main\n",
                ),
                ("version.json", r#"{"id":"1.21.4"}"#),
                (
                    "META-INF/versions.list",
                    "hash\t1.21.4\t1.21.4/paper-1.21.4.jar\n",
                ),
                ("META-INF/main-class", "org.bukkit.craftbukkit.Main\n"),
            ],
        );
        let info = detect_server(&paper).unwrap();
        assert_eq!(info.loader, ServerLoader::Paper);
        assert_eq!(info.mc_version.as_deref(), Some("1.21.4"));

        let purpur = root.join("purpur.jar");
        write_jar(
            &purpur,
            &[
                (
                    "META-INF/MANIFEST.MF",
                    "Main-Class: io.papermc.paperclip.Main\n",
                ),
                ("version.json", r#"{"id":"1.21.1"}"#),
                (
                    "META-INF/versions.list",
                    "hash\t1.21.1\t1.21.1/purpur-1.21.1.jar\n",
                ),
            ],
        );
        let info = detect_server(&purpur).unwrap();
        assert_eq!(info.loader, ServerLoader::Purpur);
        assert_eq!(info.mc_version.as_deref(), Some("1.21.1"));

        let legacy = root.join("legacy-paper.jar");
        write_jar(
            &legacy,
            &[
                (
                    "META-INF/MANIFEST.MF",
                    "Main-Class: io.papermc.paperclip.Main\n",
                ),
                ("patch.properties", "version=1.20.4\n"),
            ],
        );
        let info = detect_server(&legacy).unwrap();
        assert_eq!(info.loader, ServerLoader::Paper);
        assert_eq!(info.mc_version.as_deref(), Some("1.20.4"));

        let json_paper = root.join("json-paper.jar");
        write_jar(
            &json_paper,
            &[
                (
                    "META-INF/MANIFEST.MF",
                    "Main-Class: io.papermc.paperclip.Main\n",
                ),
                ("paperclip.json", r#"{"version":"1.20.2"}"#),
            ],
        );
        let info = detect_server(&json_paper).unwrap();
        assert_eq!(info.loader, ServerLoader::Paper);
        assert_eq!(info.mc_version.as_deref(), Some("1.20.2"));
    }

    #[test]
    fn detects_fabric_and_quilt_jars() {
        let temp = TempDir::new();
        let root = server_dir(&temp, "fabric");
        let launcher = root.join("fabric-server-launch.jar");
        write_jar(
            &launcher,
            &[
                (
                    "META-INF/MANIFEST.MF",
                    "Main-Class: net.fabricmc.installer.ServerLauncher\n",
                ),
                (
                    "install.properties",
                    "fabric-loader-version=0.16.5\ngame-version=1.21.1\n",
                ),
                ("net/fabricmc/installer/ServerLauncher.class", "fake"),
            ],
        );
        let info = detect_server(&launcher).unwrap();
        assert_eq!(info.loader, ServerLoader::Fabric);
        assert_eq!(info.mc_version.as_deref(), Some("1.21.1"));

        let metadata = root.join("fabric-mod-style.jar");
        write_jar(
            &metadata,
            &[(
                "fabric.mod.json",
                r#"{"id":"fabricloader","depends":{"minecraft":"1.20.1","java":">=17"}}"#,
            )],
        );
        let info = detect_server(&metadata).unwrap();
        assert_eq!(info.loader, ServerLoader::Fabric);
        assert_eq!(info.mc_version.as_deref(), Some("1.20.1"));

        let range = root.join("fabric-range.jar");
        write_jar(
            &range,
            &[(
                "fabric.mod.json",
                r#"{"id":"fabricloader","depends":{"minecraft":">=1.20.1"}}"#,
            )],
        );
        let info = detect_server(&range).unwrap();
        assert_eq!(info.loader, ServerLoader::Fabric);
        assert_eq!(info.mc_version, None);

        let quilt = root.join("quilt-server.jar");
        write_jar(
            &quilt,
            &[
                (
                    "fabric.mod.json",
                    r#"{"id":"fabricloader","depends":{"minecraft":"1.20.1"}}"#,
                ),
                (
                    "quilt.mod.json",
                    r#"{"quilt_loader":{"id":"quilt_loader"},"depends":[{"id":"minecraft","versions":"1.20.1"}]}"#,
                ),
            ],
        );
        let info = detect_server(&quilt).unwrap();
        assert_eq!(info.loader, ServerLoader::Quilt);
        assert_eq!(info.mc_version.as_deref(), Some("1.20.1"));
    }

    #[test]
    fn detects_proxies_and_spigot() {
        let temp = TempDir::new();
        let root = server_dir(&temp, "proxies");

        let velocity = root.join("velocity.jar");
        write_jar(
            &velocity,
            &[(
                "META-INF/MANIFEST.MF",
                "Main-Class: com.velocitypowered.proxy.Velocity\n",
            )],
        );
        let info = detect_server(&velocity).unwrap();
        assert_eq!(info.loader, ServerLoader::Velocity);
        assert_eq!(info.mc_version, None);

        let bungee = root.join("bungeecord.jar");
        write_jar(
            &bungee,
            &[(
                "META-INF/MANIFEST.MF",
                "Main-Class: net.md_5.bungee.BungeeCord\n",
            )],
        );
        let info = detect_server(&bungee).unwrap();
        assert_eq!(info.loader, ServerLoader::BungeeCord);
        assert_eq!(info.mc_version, None);

        let spigot = root.join("spigot.jar");
        write_jar(
            &spigot,
            &[
                (
                    "META-INF/MANIFEST.MF",
                    "Main-Class: org.bukkit.craftbukkit.Main\n",
                ),
                ("version.json", r#"{"id":"1.20.6"}"#),
            ],
        );
        let info = detect_server(&spigot).unwrap();
        assert_eq!(info.loader, ServerLoader::Spigot);
        assert_eq!(info.mc_version.as_deref(), Some("1.20.6"));
    }

    #[test]
    fn detects_forge_and_neoforge_args_files() {
        let temp = TempDir::new();
        let root = server_dir(&temp, "forge-server");
        let forge_args = root
            .join("libraries")
            .join("net")
            .join("minecraftforge")
            .join("forge")
            .join("1.20.1-47.3.0")
            .join("win_args.txt");
        write_text(
            &forge_args,
            "@libraries/net/minecraftforge/forge/1.20.1-47.3.0/win_args.txt\n",
        );

        let info = detect_server(&forge_args).unwrap();
        assert_eq!(path_key(&info.root_dir), path_key(&root));
        assert_eq!(info.loader, ServerLoader::Forge);
        assert_eq!(info.mc_version.as_deref(), Some("1.20.1"));
        assert_eq!(
            info.launch_target,
            LaunchTarget::ForgeArgsFile {
                args_file: canonical_display_path(&forge_args).unwrap()
            }
        );

        let neo_root = server_dir(&temp, "neoforge-server");
        let neo_args = neo_root
            .join("libraries")
            .join("net")
            .join("neoforged")
            .join("neoforge")
            .join("21.1.72")
            .join("unix_args.txt");
        write_text(
            &neo_args,
            "@libraries/net/neoforged/neoforge/21.1.72/unix_args.txt\n",
        );
        let info = detect_server(&neo_args).unwrap();
        assert_eq!(path_key(&info.root_dir), path_key(&neo_root));
        assert_eq!(info.loader, ServerLoader::NeoForge);
        assert_eq!(info.mc_version.as_deref(), Some("1.21.1"));
    }

    #[test]
    fn neoforge_versions_map_to_minecraft_versions() {
        assert_eq!(neoforge_mc_version("20.2.88").as_deref(), Some("1.20.2"));
        assert_eq!(neoforge_mc_version("20.4.237").as_deref(), Some("1.20.4"));
        assert_eq!(neoforge_mc_version("21.0.167").as_deref(), Some("1.21"));
        assert_eq!(neoforge_mc_version("21.4.10").as_deref(), Some("1.21.4"));
        assert_eq!(
            neoforge_mc_version("1.20.1-47.1.106").as_deref(),
            Some("1.20.1")
        );
        assert_eq!(neoforge_mc_version("unknown"), None);
        assert_eq!(forge_mc_version("47.3.0"), None);
    }

    #[test]
    fn scripts_wrapping_forge_args_launch_the_args_file_directly() {
        let temp = TempDir::new();
        let root = server_dir(&temp, "script-server");
        let args = root
            .join("libraries")
            .join("net")
            .join("minecraftforge")
            .join("forge")
            .join("1.20.1-47.3.0")
            .join("win_args.txt");
        write_text(&args, "args\n");
        let user_jvm_args = root.join("user_jvm_args.txt");
        write_text(&user_jvm_args, "-Xmx4G\n");
        let script = root.join("run.bat");
        write_text(
            &script,
            "@echo off\r\njava @user_jvm_args.txt @libraries/net/minecraftforge/forge/1.20.1-47.3.0/win_args.txt %*\r\npause\r\n",
        );

        let info = detect_server(&script).unwrap();
        assert_eq!(path_key(&info.root_dir), path_key(&root));
        assert_eq!(info.loader, ServerLoader::Forge);
        assert_eq!(info.mc_version.as_deref(), Some("1.20.1"));
        assert_eq!(
            info.launch_target,
            LaunchTarget::ForgeArgsFile {
                args_file: canonical_display_path(&args).unwrap()
            }
        );
        assert_eq!(fs::read_to_string(&user_jvm_args).unwrap(), "-Xmx4G\n");

        let neo_root = server_dir(&temp, "script-neo");
        let neo_args = neo_root
            .join("libraries")
            .join("net")
            .join("neoforged")
            .join("neoforge")
            .join("21.1.72")
            .join("unix_args.txt");
        write_text(&neo_args, "args\n");
        let shell = neo_root.join("run.sh");
        write_text(
            &shell,
            "#!/usr/bin/env sh\njava @user_jvm_args.txt @libraries/net/neoforged/neoforge/21.1.72/unix_args.txt \"$@\"\n",
        );
        let info = detect_server(&shell).unwrap();
        assert_eq!(info.loader, ServerLoader::NeoForge);
        assert_eq!(info.mc_version.as_deref(), Some("1.21.1"));
        assert!(matches!(
            info.launch_target,
            LaunchTarget::ForgeArgsFile { .. }
        ));
    }

    #[test]
    fn other_scripts_fall_back_to_custom_scripts() {
        let temp = TempDir::new();
        let root = server_dir(&temp, "custom");
        let script = root.join("start.bat");
        write_text(
            &script,
            "@echo off\r\njava -Xmx4G -jar custom.jar nogui\r\n",
        );
        let info = detect_server(&script).unwrap();
        assert_eq!(info.loader, ServerLoader::Custom);
        assert_eq!(info.mc_version, None);
        assert_eq!(
            info.launch_target,
            LaunchTarget::CustomScript {
                script_path: canonical_display_path(&script).unwrap()
            }
        );
        assert_eq!(path_key(&info.root_dir), path_key(&root));

        let broken = root.join("broken.sh");
        write_text(
            &broken,
            "java @libraries/net/minecraftforge/forge/1.20.1-47.3.0/win_args.txt\n",
        );
        let info = detect_server(&broken).unwrap();
        assert_eq!(info.loader, ServerLoader::Custom);
        assert!(matches!(
            info.launch_target,
            LaunchTarget::CustomScript { .. }
        ));
    }

    #[test]
    fn rejects_invalid_launch_targets() {
        let temp = TempDir::new();
        let root = server_dir(&temp, "invalid");

        let missing = root.join("missing.jar");
        assert!(matches!(
            detect_server(&missing),
            Err(BeebError::PathNotFound { .. })
        ));

        let unsupported = root.join("notes.txt");
        write_text(&unsupported, "hello");
        assert!(matches!(
            detect_server(&unsupported),
            Err(BeebError::UnsupportedLaunchFile { .. })
        ));

        let corrupt = root.join("corrupt.jar");
        write_text(&corrupt, "not a zip");
        assert!(matches!(
            detect_server(&corrupt),
            Err(BeebError::InvalidArchive { .. })
        ));

        assert!(matches!(
            detect_server(&root),
            Err(BeebError::InvalidInput { .. })
        ));

        let misplaced = root.join("win_args.txt");
        write_text(&misplaced, "args");
        assert!(matches!(
            detect_server(&misplaced),
            Err(BeebError::InvalidInput { .. })
        ));
    }

    #[test]
    fn parses_properties_escapes_blank_values_and_whitespace_separators() {
        let properties = parse_java_properties(
            "#comment\n! other comment\nlevel-type=minecraft\\:normal\nempty=\nspaced = value with space\ncolon:value\nunicode=\\u0041\\n\n",
        );
        assert_eq!(
            properties.get("level-type").map(String::as_str),
            Some("minecraft:normal")
        );
        assert_eq!(properties.get("empty").map(String::as_str), Some(""));
        assert_eq!(
            properties.get("spaced").map(String::as_str),
            Some("value with space")
        );
        assert_eq!(properties.get("colon").map(String::as_str), Some("value"));
        assert_eq!(properties.get("unicode").map(String::as_str), Some("A\n"));
        assert!(!properties.contains_key("comment"));
    }
}
