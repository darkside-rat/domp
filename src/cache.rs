use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;

pub fn dir() -> PathBuf {
    let from_env =
        |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(p) = from_env("XDG_CACHE_HOME") {
        return p.join("domp");
    }
    if let Some(p) = from_env("HOME") {
        return p.join(".cache").join("domp");
    }
    if let Some(p) = from_env("LOCALAPPDATA") {
        return p.join("domp");
    }
    std::env::temp_dir().join("domp")
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("error creating directory {}", parent.display()))?;
    }
    let text = serde_json::to_string(value).context("error serializing data")?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)
        .with_context(|| format!("error writing to file {}", tmp.display()))?;
    std::fs::rename(&tmp, path)
        .with_context(|| format!("error replacing file {}", path.display()))?;
    Ok(())
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}
