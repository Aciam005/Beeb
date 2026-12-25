pub mod detector;
pub mod java;
pub mod process;
pub mod rcon;
pub mod registry;
pub mod telemetry;

use std::path::{Path, PathBuf};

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
