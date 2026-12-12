//! User settings, saved as JSON in the app home.

use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Settings {
    /// Catalog id of the model in use.
    pub model: Option<String>,
    /// What the user said they will use the agent for (onboarding question).
    pub purpose: Option<String>,
    /// The user agreed to the hardware scan.
    pub hardware_consent: bool,
    /// Hosts the user chose to always allow (network guard).
    #[serde(default)]
    pub allowed_hosts: Vec<String>,
    /// Hosts the user chose to always block.
    #[serde(default)]
    pub blocked_hosts: Vec<String>,
    /// The user switched the OS-enforced sandbox off (it is used whenever it is set up).
    #[serde(default)]
    pub sandbox_off: bool,
    /// Context size override in tokens (0 = automatic).
    #[serde(default)]
    pub context: u32,
}

impl Settings {
    pub fn load() -> Settings {
        std::fs::read_to_string(paths::settings_file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> anyhow::Result<()> {
        paths::ensure_dirs()?;
        let tmp = paths::settings_file().with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, paths::settings_file())?; // atomic replace: a crash never leaves half a file
        Ok(())
    }
}
