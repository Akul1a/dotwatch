use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Expand a leading `~` to the user's home directory.
pub fn expand_tilde(input: &str) -> PathBuf {
    if input == "~" {
        if let Some(home) = home_dir() {
            return home;
        }
    } else if let Some(rest) = input.strip_prefix("~/") {
        if let Some(home) = home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(input)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// Turn a possibly relative / tilde path into an absolute, canonical string.
pub fn normalize_path(input: &str) -> String {
    let expanded = expand_tilde(input);
    let absolute = if expanded.is_absolute() {
        expanded
    } else {
        match std::env::current_dir() {
            Ok(cwd) => cwd.join(expanded),
            Err(_) => expanded,
        }
    };
    let resolved = std::fs::canonicalize(&absolute).unwrap_or(absolute);
    resolved.to_string_lossy().into_owned()
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Optional override for the SQLite database location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub db_path: Option<String>,
    /// Glob patterns of paths to ignore (e.g. "**/.git/**", "**/node_modules/**", "*.bak").
    #[serde(default = "default_ignore_patterns")]
    pub ignore: Vec<String>,
    /// Maximum snapshots to keep per file (older ones are pruned during capture/prune).
    #[serde(default = "default_max_snapshots")]
    pub max_snapshots_per_file: usize,
    /// Absolute paths (files or directories) to watch.
    #[serde(default)]
    pub watches: Vec<String>,
}

fn default_ignore_patterns() -> Vec<String> {
    vec![
        "**/.git/**".into(),
        "**/node_modules/**".into(),
        "**/Cache/**".into(),
        "**/Code Cache/**".into(),
        "**/GPUCache/**".into(),
        "*.bak".into(),
        "*.swp".into(),
        "*.tmp".into(),
    ]
}

fn default_max_snapshots() -> usize {
    50
}

impl Default for Config {
    fn default() -> Self {
        Self {
            db_path: None,
            ignore: default_ignore_patterns(),
            max_snapshots_per_file: default_max_snapshots(),
            watches: Vec::new(),
        }
    }
}

impl Config {
    pub fn default_path() -> PathBuf {
        expand_tilde("~/.config/dotwatch/config.toml")
    }

    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("read config {}", path.display()))?;
        let cfg = toml::from_str(&text)
            .with_context(|| format!("parse config {}", path.display()))?;
        Ok(cfg)
    }

    pub fn load_or_default() -> Result<Self> {
        let path = Self::default_path();
        if path.exists() {
            Self::load(&path)
        } else {
            Ok(Self::default())
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .with_context(|| format!("create {}", parent.display()))?;
            }
        }
        let text = toml::to_string_pretty(self).context("serialize config")?;
        std::fs::write(path, text).with_context(|| format!("write config {}", path.display()))?;
        Ok(())
    }

    pub fn resolved_db_path(&self) -> PathBuf {
        match &self.db_path {
            Some(p) => expand_tilde(p),
            None => default_db_path(),
        }
    }
}

pub fn default_db_path() -> PathBuf {
    expand_tilde("~/.local/share/dotwatch/snapshots.db")
}
