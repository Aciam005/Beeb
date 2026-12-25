pub mod backups;
pub mod detector;
pub mod java;
pub mod mods;
pub mod ops;
pub mod players;
pub mod process;
pub mod properties;
pub mod rcon;
pub mod registry;
pub mod telemetry;

use crate::models::BeebError;
use serde::Serialize;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;

fn strip_verbatim_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            let bytes = rest.as_bytes();
            if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
                return PathBuf::from(rest);
            }
        }
    }
    path
}

pub(crate) fn normalize_display_path(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    strip_verbatim_prefix(absolute)
}

pub(crate) fn canonical_display_path(path: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(path).map(strip_verbatim_prefix)
}

pub(crate) fn path_key(path: &Path) -> String {
    let resolved = canonical_display_path(path).unwrap_or_else(|_| normalize_display_path(path));
    let text = resolved.to_string_lossy().into_owned();
    #[cfg(windows)]
    {
        text.to_lowercase()
    }
    #[cfg(not(windows))]
    {
        text
    }
}

pub(crate) fn is_same_or_descendant(child: &Path, ancestor: &Path) -> bool {
    let child = path_key(child);
    let ancestor = path_key(ancestor);
    if child == ancestor {
        return true;
    }
    let prefix = if ancestor.ends_with(std::path::MAIN_SEPARATOR) {
        ancestor
    } else {
        format!("{ancestor}{}", std::path::MAIN_SEPARATOR)
    };
    child.starts_with(&prefix)
}

pub(crate) fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), BeebError> {
    let parent = path.parent().ok_or_else(|| BeebError::Io {
        message: format!("Path has no parent directory: {}", path.display()),
    })?;
    fs::create_dir_all(parent).map_err(|error| BeebError::Io {
        message: format!("Failed to create {}: {error}", parent.display()),
    })?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let temp_path = parent.join(format!(".{file_name}.{}.tmp", Uuid::new_v4()));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&temp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp_path, path)
    })();
    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(BeebError::Io {
            message: format!("Failed to write {}: {error}", path.display()),
        });
    }
    Ok(())
}

pub(crate) fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), BeebError> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    write_bytes_atomic(path, &bytes)
}

pub(crate) fn read_json_or_default<T>(path: &Path) -> Result<T, BeebError>
where
    T: serde::de::DeserializeOwned + Default,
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

#[cfg(test)]
pub(crate) struct TempDir {
    path: PathBuf,
}

#[cfg(test)]
impl TempDir {
    pub(crate) fn new() -> Self {
        let path = std::env::temp_dir().join(format!("beeb-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

#[cfg(test)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
