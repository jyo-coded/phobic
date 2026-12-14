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
    /// The optional package "eye"
    pub effects: Effects,
}

/// What is switched on of the optional package "eye". Nothing of it is loaded unless it is installed and `on`.
#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(default)]
pub struct Effects {
    pub on: bool,
    /// Terminal look: font, colours, prompt
    pub theme: bool,
    /// Which of its colours: the name of a theme in the package. Empty: the one that fits light or dark
    pub scheme: String,
    /// Status line under the main frame
    pub line: bool,
    pub eye: bool,
    /// In the terminal: the eye as a picture made of tiny letters, where the terminal can show one
    pub picture: bool,
    /// Where you put the eye: how far from left and top, 0 to 1. None: where it finds room by itself
    pub place: Option<(f32, f32)>,
    /// Width of the eye in pixels
    pub width: u32,
    /// It reads your request when it arrives
    pub scan: bool,
    /// It follows the answer and the running step
    pub track: bool,
    /// It blinks, glances, follows the pointer and dozes off
    pub idle: bool,
    /// The characters it is made of rise from bottom to top
    pub rise: bool,
    /// A line from the eye to the pointer
    pub pointer: bool,
    /// What the eye and the model really do, in figures above the eye
    pub gauge: bool,
    /// When it reads an answer again, the words vanish and come back
    pub replay: bool,
    /// New words settle out of loose characters
    pub reveal: bool,
    /// A band of loose characters passes when another page or session opens
    pub zap: bool,
    /// Characters in the message box that light up around the pointer
    pub field: bool,
    /// Poses instead of movements
    pub calm: bool,
}

impl Default for Effects {
    fn default() -> Effects {
        Effects { on: false, theme: true, scheme: String::new(), line: true, eye: true, picture: true, place: None, width: 220, scan: true, track: true, idle: true, rise: true, pointer: true, gauge: true, replay: true, reveal: true, zap: true, field: true, calm: false }
    }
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
            effects: Default::default(),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_from_before_the_effects_still_load() {
        let s: Settings = serde_json::from_str(r#"{ "model": "qwen3-4b-2507", "verify": false }"#).unwrap();
        assert!(!s.verify && !s.effects.on && s.effects.eye && s.effects.width == 220, "the package is off until you switch it on");
        // from its first version, which had three sizes instead of a width
        let s: Settings = serde_json::from_str(r#"{ "effects": { "on": true, "idle": false, "size": 3 } }"#).unwrap();
        assert!(s.effects.on && !s.effects.idle && s.effects.reveal && s.effects.pointer && s.effects.place.is_none());
    }
}
