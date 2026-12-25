use crate::models::{
    BeebError, ModEntry, ModFolder, ModFolderInfo, ModListing, ServerEntry, ServerLoader,
};
use serde_json::Value;
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;
use zip::ZipArchive;

const MAX_METADATA_BYTES: u64 = 256 * 1024;

struct ParsedMetadata {
    name: Option<String>,
    version: Option<String>,
}

pub fn list_mods(
    entry: &ServerEntry,
    requested: Option<ModFolder>,
) -> Result<ModListing, BeebError> {
    let root = &entry.root_dir;
    let preferred = preferred_folder(entry.loader);
    let existing: Vec<ModFolder> = [ModFolder::Mods, ModFolder::Plugins]
        .into_iter()
        .filter(|folder| root.join(folder.dir_name()).is_dir())
        .collect();
    let selected = requested.or_else(|| match preferred {
        Some(folder) if existing.is_empty() || existing.contains(&folder) => Some(folder),
        _ => existing.first().copied().or(preferred),
    });

    let mut kinds = Vec::new();
    for folder in [ModFolder::Mods, ModFolder::Plugins] {
        if existing.contains(&folder) || selected == Some(folder) {
            kinds.push(folder);
        }
    }
    let folders = kinds
        .into_iter()
        .map(|kind| {
            let path = root.join(kind.dir_name());
            ModFolderInfo {
                kind,
                exists: path.is_dir(),
                path,
            }
        })
        .collect();

    let entries = match selected {
        Some(folder) => scan_folder(&root.join(folder.dir_name()))?,
        None => Vec::new(),
    };

    Ok(ModListing {
        folders,
        selected,
        entries,
    })
}

pub fn toggle_mod(
    entry: &ServerEntry,
    folder: ModFolder,
    file_name: &str,
) -> Result<ModListing, BeebError> {
    validate_file_name(file_name)?;
    let dir = existing_folder_path(entry, folder)?;
    let source = dir.join(file_name);
    if !source.is_file() {
        return Err(BeebError::PathNotFound {
            path: source.display().to_string(),
        });
    }
    if file_name.contains(['/', '\\']) {
        return Err(invalid_input("Invalid mod file name."));
    }

    let target_name = if let Some(base) = file_name.strip_suffix(".jar.disabled") {
        format!("{base}.jar")
    } else if file_name.ends_with(".jar") {
        format!("{file_name}.disabled")
    } else {
        return Err(invalid_input(
            "Only .jar and .jar.disabled files can be toggled.",
        ));
    };
    let target = dir.join(&target_name);
    if target.exists() {
        return Err(invalid_input(format!(
            "Cannot toggle {}: {} already exists.",
            file_name, target_name
        )));
    }
    fs::rename(&source, &target).map_err(|error| BeebError::Io {
        message: format!("Failed to rename {}: {error}", source.display()),
    })?;
    list_mods(entry, Some(folder))
}

pub fn install_mod_files(
    entry: &ServerEntry,
    folder: ModFolder,
    source_paths: &[PathBuf],
) -> Result<ModListing, BeebError> {
    if source_paths.is_empty() {
        return list_mods(entry, Some(folder));
    }
    let dir = entry.root_dir.join(folder.dir_name());
    fs::create_dir_all(&dir).map_err(|error| BeebError::Io {
        message: format!("Failed to create {}: {error}", dir.display()),
    })?;

    let mut plans = Vec::new();
    let mut names = HashSet::new();
    for source in source_paths {
        if !source.is_file() {
            return Err(BeebError::PathNotFound {
                path: source.display().to_string(),
            });
        }
        let Some(file_name) = source.file_name().and_then(|name| name.to_str()) else {
            return Err(invalid_input("Source file name is not valid UTF-8."));
        };
        validate_file_name(file_name)?;
        if !file_name.ends_with(".jar") {
            return Err(invalid_input(format!(
                "Only .jar files can be installed (got {file_name})."
            )));
        }
        let destination = dir.join(file_name);
        if destination.exists() || !names.insert(file_name.to_ascii_lowercase()) {
            return Err(invalid_input(format!(
                "{file_name} already exists in {}.",
                dir.display()
            )));
        }
        plans.push((source.clone(), file_name.to_string(), destination));
    }

    let mut installed = Vec::new();
    for (source, file_name, destination) in plans {
        let temp = dir.join(format!(".{file_name}.{}.tmp", Uuid::new_v4()));
        let result = (|| -> io::Result<()> {
            fs::copy(&source, &temp)?;
            OpenOptions::new().write(true).open(&temp)?.sync_all()?;
            fs::rename(&temp, &destination)
        })();
        if let Err(error) = result {
            let _ = fs::remove_file(&temp);
            for path in installed {
                let _ = fs::remove_file(path);
            }
            return Err(BeebError::Io {
                message: format!("Failed to install {}: {error}", source.display()),
            });
        }
        installed.push(destination);
    }
    list_mods(entry, Some(folder))
}

pub fn delete_mod(
    entry: &ServerEntry,
    folder: ModFolder,
    file_name: &str,
) -> Result<ModListing, BeebError> {
    validate_file_name(file_name)?;
    if !file_name.ends_with(".jar") && !file_name.ends_with(".jar.disabled") {
        return Err(invalid_input(
            "Only .jar or .jar.disabled files can be deleted.",
        ));
    }
    let dir = existing_folder_path(entry, folder)?;
    let path = dir.join(file_name);
    if !path.is_file() {
        return Err(BeebError::PathNotFound {
            path: path.display().to_string(),
        });
    }
    fs::remove_file(&path).map_err(|error| BeebError::Io {
        message: format!("Failed to delete {}: {error}", path.display()),
    })?;
    list_mods(entry, Some(folder))
}

fn preferred_folder(loader: ServerLoader) -> Option<ModFolder> {
    match loader {
        ServerLoader::Paper
        | ServerLoader::Spigot
        | ServerLoader::Purpur
        | ServerLoader::Velocity
        | ServerLoader::BungeeCord => Some(ModFolder::Plugins),
        ServerLoader::Fabric
        | ServerLoader::Forge
        | ServerLoader::NeoForge
        | ServerLoader::Quilt => Some(ModFolder::Mods),
        ServerLoader::Vanilla | ServerLoader::Custom => None,
    }
}

fn existing_folder_path(entry: &ServerEntry, folder: ModFolder) -> Result<PathBuf, BeebError> {
    let dir = entry.root_dir.join(folder.dir_name());
    if !dir.is_dir() {
        return Err(BeebError::PathNotFound {
            path: dir.display().to_string(),
        });
    }
    Ok(dir)
}

fn validate_file_name(file_name: &str) -> Result<(), BeebError> {
    if file_name.is_empty()
        || file_name == "."
        || file_name == ".."
        || file_name.contains(['/', '\\', '\0'])
    {
        return Err(invalid_input("Invalid mod file name."));
    }
    let mut components = Path::new(file_name).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(invalid_input("Invalid mod file name.")),
    }
}

fn scan_folder(dir: &Path) -> Result<Vec<ModEntry>, BeebError> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let read_dir = fs::read_dir(dir).map_err(|error| BeebError::Io {
        message: format!("Failed to read {}: {error}", dir.display()),
    })?;
    let mut entries = Vec::new();
    for item in read_dir {
        let item = item.map_err(|error| BeebError::Io {
            message: format!("Failed to read {}: {error}", dir.display()),
        })?;
        let path = item.path();
        if !path.is_file() {
            continue;
        }
        let Some(file_name) = item.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let (enabled, fallback_name) = if let Some(base) = file_name.strip_suffix(".jar.disabled") {
            (false, base.to_string())
        } else if let Some(base) = file_name.strip_suffix(".jar") {
            (true, base.to_string())
        } else {
            continue;
        };
        let size_bytes = item.metadata().map(|metadata| metadata.len()).unwrap_or(0);
        let metadata = read_jar_metadata(&path);
        entries.push(ModEntry {
            file_name,
            display_name: metadata
                .name
                .filter(|name| !name.is_empty())
                .unwrap_or(fallback_name),
            version: metadata.version.filter(|version| !version.is_empty()),
            size_bytes,
            enabled,
        });
    }
    entries.sort_by(|left, right| {
        left.display_name
            .to_ascii_lowercase()
            .cmp(&right.display_name.to_ascii_lowercase())
            .then_with(|| left.file_name.cmp(&right.file_name))
    });
    Ok(entries)
}

fn read_jar_metadata(path: &Path) -> ParsedMetadata {
    let mut archive = match File::open(path)
        .ok()
        .and_then(|file| ZipArchive::new(file).ok())
    {
        Some(archive) => archive,
        None => return empty_metadata(),
    };
    let manifest_version = read_zip_text(&mut archive, "META-INF/MANIFEST.MF")
        .and_then(|text| manifest_attribute(&text, "Implementation-Version"));

    for marker in ["paper-plugin.yml", "plugin.yml"] {
        if let Some(text) = read_zip_text(&mut archive, marker) {
            let metadata = ParsedMetadata {
                name: yaml_top_level(&text, "name"),
                version: yaml_top_level(&text, "version"),
            };
            if metadata.name.is_some() || metadata.version.is_some() {
                return metadata;
            }
        }
    }

    if let Some(text) = read_zip_text(&mut archive, "quilt.mod.json") {
        if let Ok(value) = serde_json::from_str::<Value>(&text) {
            let loader = value.get("quilt_loader");
            let metadata = ParsedMetadata {
                name: loader
                    .and_then(|loader| loader.pointer("/metadata/name"))
                    .and_then(Value::as_str)
                    .or_else(|| value.get("name").and_then(Value::as_str))
                    .map(clean_string),
                version: loader
                    .and_then(|loader| loader.get("version"))
                    .and_then(Value::as_str)
                    .or_else(|| value.get("version").and_then(Value::as_str))
                    .map(clean_string),
            };
            if metadata.name.is_some() || metadata.version.is_some() {
                return metadata;
            }
        }
    }

    if let Some(text) = read_zip_text(&mut archive, "fabric.mod.json") {
        if let Ok(value) = serde_json::from_str::<Value>(&text) {
            let metadata = ParsedMetadata {
                name: value
                    .get("name")
                    .and_then(Value::as_str)
                    .or_else(|| value.get("id").and_then(Value::as_str))
                    .map(clean_string),
                version: value
                    .get("version")
                    .and_then(Value::as_str)
                    .map(clean_string),
            };
            if metadata.name.is_some() || metadata.version.is_some() {
                return metadata;
            }
        }
    }

    for marker in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        if let Some(text) = read_zip_text(&mut archive, marker) {
            let metadata = parse_mods_toml(&text, manifest_version.as_deref());
            if metadata.name.is_some() || metadata.version.is_some() {
                return metadata;
            }
        }
    }

    empty_metadata()
}

fn empty_metadata() -> ParsedMetadata {
    ParsedMetadata {
        name: None,
        version: None,
    }
}

fn clean_string(value: &str) -> String {
    value.trim().to_string()
}

fn read_zip_text(archive: &mut ZipArchive<File>, name: &str) -> Option<String> {
    let file = archive.by_name(name).ok()?;
    if file.size() > MAX_METADATA_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_METADATA_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_METADATA_BYTES {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn manifest_attribute(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim().eq_ignore_ascii_case(key) {
            let value = value.trim().to_string();
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
}

fn yaml_top_level(text: &str, key: &str) -> Option<String> {
    for raw_line in text.lines() {
        if raw_line.starts_with([' ', '\t']) {
            continue;
        }
        let line = strip_comment(raw_line).trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.trim() == key {
            let value = unquote_scalar(value.trim());
            if !value.is_empty() {
                return Some(value);
            }
        }
    }
    None
}

fn parse_mods_toml(text: &str, manifest_version: Option<&str>) -> ParsedMetadata {
    let mut in_mods = false;
    let mut display_name = None;
    let mut mod_id = None;
    let mut version = None;

    for raw_line in text.lines() {
        let line = strip_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("[[") {
            if in_mods && (display_name.is_some() || mod_id.is_some() || version.is_some()) {
                break;
            }
            in_mods = line == "[[mods]]";
            continue;
        }
        if line.starts_with('[') {
            in_mods = false;
            continue;
        }
        if !in_mods {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = unquote_scalar(value.trim());
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "displayName" => display_name = Some(value),
            "modId" => mod_id = Some(value),
            "version" => {
                version = if value.contains("${file.jarVersion}") {
                    manifest_version.map(|manifest| value.replace("${file.jarVersion}", manifest))
                } else {
                    Some(value)
                };
            }
            _ => {}
        }
    }

    ParsedMetadata {
        name: display_name.or(mod_id),
        version,
    }
}

fn strip_comment(text: &str) -> &str {
    let mut quote = None;
    let mut escaped = false;
    let mut previous_whitespace = true;
    for (index, ch) in text.char_indices() {
        if let Some(active) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' && active == '"' {
                escaped = true;
            } else if ch == active {
                quote = None;
            }
            previous_whitespace = ch.is_whitespace();
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '#' && previous_whitespace {
            return &text[..index];
        }
        previous_whitespace = ch.is_whitespace();
    }
    text
}

fn unquote_scalar(value: &str) -> String {
    let value = value.trim();
    if let Some(inner) = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        let mut output = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch != '\\' {
                output.push(ch);
                continue;
            }
            match chars.next() {
                Some('n') => output.push('\n'),
                Some('t') => output.push('\t'),
                Some('r') => output.push('\r'),
                Some('"') => output.push('"'),
                Some('\\') => output.push('\\'),
                Some(other) => {
                    output.push('\\');
                    output.push(other);
                }
                None => {}
            }
        }
        return output;
    }
    if let Some(inner) = value
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
    {
        return inner.replace("''", "'");
    }
    value.to_string()
}

fn invalid_input(message: impl Into<String>) -> BeebError {
    BeebError::InvalidInput {
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::LaunchTarget;
    use crate::services::TempDir;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn write_jar(path: &Path, entries: &[(&str, &str)]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut zip = ZipWriter::new(File::create(path).unwrap());
        for (name, content) in entries {
            zip.start_file(*name, SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    fn test_entry(temp: &TempDir, loader: ServerLoader) -> ServerEntry {
        let root = temp.path().join("server");
        fs::create_dir_all(&root).unwrap();
        ServerEntry::new(
            "Test",
            &root,
            LaunchTarget::Jar {
                jar_path: root.join("server.jar"),
            },
            loader,
            Some("1.20.4".to_string()),
        )
    }

    #[test]
    fn parses_all_supported_jar_metadata_formats() {
        let temp = TempDir::new();
        let dir = temp.path().join("jars");
        type Fixture<'a> = (&'a str, Vec<(&'a str, &'a str)>, &'a str, &'a str);
        let fixtures: Vec<Fixture> = vec![
            (
                "plugins",
                vec![("plugin.yml", "name: Essentials\nversion: '2.19.0' # comment\nmain: x\n")],
                "Essentials",
                "2.19.0",
            ),
            (
                "mods",
                vec![("META-INF/mods.toml", "modLoader=\"javafml\"\n[[mods]]\nmodId=\"jei\"\ndisplayName=\"Just Enough Items\"\nversion=\"15.2.0\"\n")],
                "Just Enough Items",
                "15.2.0",
            ),
            (
                "mods",
                vec![
                    ("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\nImplementation-Version: 1.2.3\n"),
                    ("META-INF/neoforge.mods.toml", "[[mods]]\nmodId=\"example\"\nversion=\"${file.jarVersion}\"\n"),
                ],
                "example",
                "1.2.3",
            ),
            (
                "mods",
                vec![("fabric.mod.json", r#"{"id":"lithium","name":"Lithium","version":"0.12.1"}"#)],
                "Lithium",
                "0.12.1",
            ),
            (
                "mods",
                vec![("quilt.mod.json", r#"{"quilt_loader":{"id":"qsl","version":"6.0.0","metadata":{"name":"Quilt Standard Libraries"}}}"#)],
                "Quilt Standard Libraries",
                "6.0.0",
            ),
        ];

        for (index, (folder, entries, expected_name, expected_version)) in
            fixtures.iter().enumerate()
        {
            let path = dir.join(folder).join(format!("fixture-{index}.jar"));
            write_jar(&path, entries);
            let metadata = read_jar_metadata(&path);
            assert_eq!(metadata.name.as_deref(), Some(*expected_name));
            assert_eq!(metadata.version.as_deref(), Some(*expected_version));
        }

        let broken = dir.join("broken.jar");
        fs::write(&broken, "not a zip").unwrap();
        let metadata = read_jar_metadata(&broken);
        assert!(metadata.name.is_none() && metadata.version.is_none());
    }

    #[test]
    fn resolves_folders_lists_toggles_installs_and_deletes() {
        let temp = TempDir::new();
        let entry = test_entry(&temp, ServerLoader::Paper);
        fs::create_dir_all(entry.root_dir.join("plugins")).unwrap();
        fs::create_dir_all(entry.root_dir.join("mods")).unwrap();

        let listing = list_mods(&entry, None).unwrap();
        assert_eq!(listing.selected, Some(ModFolder::Plugins));
        assert_eq!(listing.folders.len(), 2);
        assert!(listing.folders.iter().all(|folder| folder.exists));

        let source = temp.path().join("Source Plugin.jar");
        write_jar(
            &source,
            &[("plugin.yml", "name: Source Plugin\nversion: 1.0.0\n")],
        );
        let listing =
            install_mod_files(&entry, ModFolder::Plugins, std::slice::from_ref(&source)).unwrap();
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(listing.entries[0].display_name, "Source Plugin");
        assert!(listing.entries[0].enabled);
        assert!(matches!(
            install_mod_files(&entry, ModFolder::Plugins, &[source]),
            Err(BeebError::InvalidInput { .. })
        ));

        let listing = toggle_mod(&entry, ModFolder::Plugins, "Source Plugin.jar").unwrap();
        assert!(!listing.entries[0].enabled);
        assert_eq!(listing.entries[0].file_name, "Source Plugin.jar.disabled");

        fs::write(temp.path().join("dummy.jar"), b"x").unwrap();
        fs::write(
            entry.root_dir.join("plugins/Source Plugin.jar"),
            b"conflict",
        )
        .unwrap();
        assert!(matches!(
            toggle_mod(&entry, ModFolder::Plugins, "Source Plugin.jar.disabled"),
            Err(BeebError::InvalidInput { .. })
        ));
        fs::remove_file(entry.root_dir.join("plugins/Source Plugin.jar")).unwrap();

        let listing = toggle_mod(&entry, ModFolder::Plugins, "Source Plugin.jar.disabled").unwrap();
        assert!(listing.entries[0].enabled);
        let listing = delete_mod(&entry, ModFolder::Plugins, "Source Plugin.jar").unwrap();
        assert!(listing.entries.is_empty());

        assert!(matches!(
            delete_mod(&entry, ModFolder::Plugins, "../server.jar"),
            Err(BeebError::InvalidInput { .. })
        ));
    }

    #[test]
    fn creates_preferred_folder_when_install_target_is_missing() {
        let temp = TempDir::new();
        let entry = test_entry(&temp, ServerLoader::Fabric);
        let listing = list_mods(&entry, None).unwrap();
        assert_eq!(listing.selected, Some(ModFolder::Mods));
        assert_eq!(listing.folders[0].kind, ModFolder::Mods);
        assert!(!listing.folders[0].exists);

        let source = temp.path().join("Sodium.jar");
        write_jar(
            &source,
            &[(
                "fabric.mod.json",
                r#"{"id":"sodium","name":"Sodium","version":"0.5"}"#,
            )],
        );
        let listing = install_mod_files(&entry, ModFolder::Mods, &[source]).unwrap();
        assert_eq!(listing.entries.len(), 1);
        assert!(listing.folders[0].exists);
    }
}
