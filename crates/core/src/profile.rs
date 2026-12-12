//! Behavior profiles: a model-specific refusal adapter plus its measured strengths.
//!
//! A profile is only valid for the exact model file it was built from (`model_sha256`): the adapter is computed from
//! that file's dequantized weights.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Debug, Clone, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Profile {
    pub model_sha256: String,
    /// Adapter file name inside the profiles folder
    pub adapter: String,
    /// Strength reaching the refusal target on the selection set
    pub recommended: f32,
    /// One step stronger
    pub strong: f32,
    /// One-line description of how it was built
    #[serde(default)]
    pub method: String,
    /// Held-out measurements shown on the report card (free-form)
    #[serde(default)]
    #[ts(type = "any")]
    pub report: serde_json::Value,
}

impl Profile {
    pub fn adapter_path(&self) -> PathBuf {
        paths::profiles().join(&self.adapter)
    }
}

/// The profile saved for a model file, if any (`profiles/<sha256 prefix>.json`).
pub fn for_model(model_sha256: &str) -> Option<Profile> {
    let path = profile_file(model_sha256);
    let p: Profile = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    (p.model_sha256.eq_ignore_ascii_case(model_sha256) && p.adapter_path().exists()).then_some(p)
}

pub fn profile_file(model_sha256: &str) -> PathBuf {
    paths::profiles().join(format!("{}.json", &model_sha256[..16.min(model_sha256.len())]))
}

pub fn save(p: &Profile) -> anyhow::Result<()> {
    std::fs::create_dir_all(paths::profiles())?;
    std::fs::write(profile_file(&p.model_sha256), serde_json::to_vec_pretty(p)?)?;
    Ok(())
}

/// Copies an adapter file into the profiles folder and records it.
pub fn install(model_sha256: &str, adapter: &Path, recommended: f32, strong: f32, method: &str, report: serde_json::Value) -> anyhow::Result<Profile> {
    std::fs::create_dir_all(paths::profiles())?;
    let name = format!("{}.lora.gguf", &model_sha256[..16]);
    std::fs::copy(adapter, paths::profiles().join(&name))?;
    let p = Profile { model_sha256: model_sha256.to_string(), adapter: name, recommended, strong, method: method.into(), report };
    save(&p)?;
    Ok(p)
}
