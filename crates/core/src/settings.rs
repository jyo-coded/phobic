//! User settings, saved as JSON in the app home.

use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct Settings {
    /// Catalog id of the model in use.
    pub model: Option<String>,
    /// What the user said they will use the agent for (onboarding question).
    pub purpose: Option<String>,
    /// The user agreed to the hardware scan.
    pub hardware_consent: bool,
    /// Hosts the user chose to always allow (network guard).
    pub allowed_hosts: Vec<String>,
    /// Hosts the user chose to always block.
    pub blocked_hosts: Vec<String>,
    /// The user switched the OS-enforced sandbox off (it is used whenever it is set up).
    pub sandbox_off: bool,
    /// Hold every connection until you decide, even to sites that are normally allowed.
    pub hold_connections: bool,
    /// Run the project's tests after the agent changed files, and let it fix what fails.
    pub verify: bool,
    /// Minutes without work after which the model is unloaded, so the GPU is free for other programs (0 = never).
    pub sleep_minutes: u32,
    /// How new sessions start.
    pub permission: crate::policy::Permission,
    /// Address of another engine with an OpenAI-compatible API (empty: use the built-in engine).
    pub engine_url: String,
    pub engine_model: String,
    /// "system", "light" or "dark"
    pub theme: String,
    /// Context size override in tokens (0 = automatic).
    pub context: u32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            model: None,
            purpose: None,
            hardware_consent: false,
            allowed_hosts: vec![],
            blocked_hosts: vec![],
            sandbox_off: false,
            hold_connections: false,
            verify: true,
            sleep_minutes: 10,
            permission: Default::default(),
            engine_url: String::new(),
            engine_model: String::new(),
            theme: "system".into(),
            context: 0,
        }
    }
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
