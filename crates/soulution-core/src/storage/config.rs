use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppConfig {
    pub storage_dir: PathBuf,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            storage_dir: default_storage_dir(),
        }
    }
}

impl AppConfig {
    /// Load persisted configuration, falling back to `~/Documents/Soulution` if absent or unreadable.
    pub fn load() -> Self {
        let Some(path) = config_file_path() else {
            return Self::default();
        };
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        toml::from_str::<Self>(&raw).unwrap_or_default()
    }

    /// Persist user settings atomically to the platform config directory.
    pub fn save(&self) -> Result<()> {
        let path = config_file_path()
            .context("Could not determine platform configuration directory")?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create config directory {}", parent.display()))?;
            let encoded = toml::to_string_pretty(self)?;
            let mut tmp = NamedTempFile::new_in(parent)?;
            use std::io::Write;
            tmp.write_all(encoded.as_bytes())?;
            tmp.flush()?;
            tmp.persist(&path)
                .map_err(|e| anyhow::anyhow!("Failed to persist config: {}", e))?;
        }
        Ok(())
    }

    pub fn set_storage_dir(&mut self, dir: impl Into<PathBuf>) -> Result<()> {
        self.storage_dir = expand_tilde(&dir.into());
        self.save()
    }
}

/// Default location: `~/Documents/Soulution`.
pub fn default_storage_dir() -> PathBuf {
    if let Some(user_dirs) = UserDirs::new() {
        if let Some(docs) = user_dirs.document_dir() {
            return docs.join("Soulution");
        }
        return user_dirs.home_dir().join("Documents").join("Soulution");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join("Documents").join("Soulution");
    }
    PathBuf::from("Soulution")
}

pub fn config_file_path() -> Option<PathBuf> {
    ProjectDirs::from("com", "soulution", "soulution").map(|d| d.config_dir().join("config.toml"))
}

/// Expand leading `~` or `~/` to the user's home directory.
pub fn expand_tilde(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if raw == "~" {
        if let Some(user_dirs) = UserDirs::new() {
            return user_dirs.home_dir().to_path_buf();
        }
    } else if let Some(rest) = raw.strip_prefix("~/")
        && let Some(user_dirs) = UserDirs::new()
    {
        return user_dirs.home_dir().join(rest);
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_dir_ends_with_soulution() {
        let dir = default_storage_dir();
        assert_eq!(dir.file_name().and_then(|s| s.to_str()), Some("Soulution"));
    }

    #[test]
    fn expand_tilde_resolves_home() {
        let expanded = expand_tilde(Path::new("~/Documents/Soulution"));
        assert!(expanded.ends_with("Documents/Soulution"));
        assert!(!expanded.to_string_lossy().starts_with('~'));
    }
}
