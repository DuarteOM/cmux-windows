//! Session restore: tabs and working directories are saved on exit and
//! reopened on launch. Live processes are not checkpointed — each restored
//! tab starts a fresh shell in its saved directory, exactly like cmux.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedTab {
    pub name: String,
    /// Working directory to reopen, if it still exists.
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub version: u32,
    pub tabs: Vec<SavedTab>,
    pub active_tab: usize,
}

/// Path of the session file.
pub fn session_path() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("cmux-windows").join("session.json"))
}

pub fn save(snapshot: &SessionSnapshot) -> std::io::Result<()> {
    let Some(path) = session_path() else {
        return Ok(());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(snapshot)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    std::fs::write(&path, text)
}

pub fn load() -> Option<SessionSnapshot> {
    let path = session_path()?;
    let text = std::fs::read_to_string(path).ok()?;
    let snapshot: SessionSnapshot = serde_json::from_str(&text).ok()?;
    if snapshot.version != 1 {
        return None;
    }
    Some(snapshot)
}
