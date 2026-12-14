//! Where the app keeps its files.
//!
//! Resolution order:
//! 1. `PHOBIC_HOME` environment variable
//! 2. portable mode: a file named `portable` next to the executable → `<exe dir>/home`
//! 3. `%LOCALAPPDATA%\\PHOBIC` (Windows) or `~/.local/share/phobic`
//!
//! Before 2026-12-14 the product had no name, and everything was called after "Local Coding Agent". Whoever has data in
//! such a folder goes on with it where it is: it can be many gigabytes of models, and an older version may still use it.

use std::path::{Path, PathBuf};

/// One of the app's own environment variables, `PHOBIC_<name>`, also under the name it had before (`AGENT_<name>`).
pub fn var(name: &str) -> Option<String> {
    ["PHOBIC", "AGENT"].iter().find_map(|brand| std::env::var(format!("{brand}_{name}")).ok()).filter(|v| !v.trim().is_empty())
}

pub fn home() -> PathBuf {
    if let Some(dir) = var("HOME") {
        return PathBuf::from(dir);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("portable").exists() {
                return dir.join("home");
            }
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return either(Path::new(&local), "PHOBIC", "LocalCodingAgent");
    }
    let base = std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."));
    either(&base.join(".local").join("share"), "phobic", "local-coding-agent")
}

/// The folder `name`, unless there is none yet but one with settings or sessions under its old name.
fn either(base: &Path, name: &str, old: &str) -> PathBuf {
    let holds = |d: &Path| d.join("settings.json").exists() || d.join("history.db").exists();
    let (new, old) = (base.join(name), base.join(old));
    if !holds(&new) && holds(&old) { old } else { new }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_from_before_the_name_is_found() {
        let base = std::env::temp_dir().join(format!("phobic-paths-{}", std::process::id()));
        let (new, old) = (base.join("PHOBIC"), base.join("LocalCodingAgent"));
        let found = || either(&base, "PHOBIC", "LocalCodingAgent");
        assert_eq!(found(), new, "a new installation");
        std::fs::create_dir_all(&old).unwrap();
        assert_eq!(found(), new, "an empty folder is no data");
        std::fs::write(old.join("settings.json"), "{}").unwrap();
        std::fs::create_dir_all(new.join("logs")).unwrap();
        assert_eq!(found(), old);
        std::fs::write(new.join("history.db"), "").unwrap();
        assert_eq!(found(), new, "once there is data under the new name, that is used");
        std::fs::remove_dir_all(base).unwrap();
    }
}
