//! Where the app keeps its files.
//!
//! Resolution order:
//! 1. `AGENT_HOME` environment variable
//! 2. portable mode: a file named `portable` next to the executable → `<exe dir>/home`
//! 3. `%LOCALAPPDATA%\LocalCodingAgent` (Windows) or `~/.local/share/local-coding-agent`
//!
//! The folder name is a placeholder until the product is named.

use std::path::PathBuf;

pub fn home() -> PathBuf {
    if let Ok(dir) = std::env::var("AGENT_HOME") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("portable").exists() {
                return dir.join("home");
            }
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local).join("LocalCodingAgent");
    }
    let base = std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
    base.join(".local").join("share").join("local-coding-agent")
}

pub fn engines() -> PathBuf {
    home().join("engines")
}
pub fn models() -> PathBuf {
    home().join("models")
}
pub fn profiles() -> PathBuf {
    home().join("profiles")
}
pub fn logs() -> PathBuf {
    home().join("logs")
}
pub fn settings_file() -> PathBuf {
    home().join("settings.json")
}

pub fn ensure_dirs() -> std::io::Result<()> {
    for d in [engines(), models(), profiles(), logs()] {
        std::fs::create_dir_all(d)?;
    }
    Ok(())
}
