//! What the CLI and the desktop app share: setup state, installs, the memory plan, and starting a session.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use serde::Serialize;

use crate::catalog::{self, Model};
use crate::engine::{self, Engine, StartOptions};
use crate::guard::{Approver, Guard};
use crate::hw::{self, Hardware};
use crate::policy::Policy;
use crate::profile::{self, Profile};
use crate::proxy::{self, Proxy};
use crate::settings::Settings;
use crate::{download, paths};

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub home: String,
    pub engine_installed: bool,
    pub purpose: Option<String>,
    pub hardware_consent: bool,
    pub model: Option<String>,
    pub model_name: Option<String>,
    pub model_installed: bool,
    pub profile: Option<Profile>,
    /// Setup is complete: engine and model are installed
    pub ready: bool,
}

pub fn status() -> Status {
    let s = Settings::load();
    let model = s.model.as_deref().and_then(catalog::find);
    let model_installed = model.map(model_ready).unwrap_or(false);
    let prof = model.filter(|m| model_ready(m)).and_then(|m| profile::for_model(m.sha256).or_else(|| install_bundled_profile(m).ok().flatten()));
    Status {
        home: paths::home().display().to_string(),
        engine_installed: engine::installed(),
        purpose: s.purpose.clone(),
        hardware_consent: s.hardware_consent,
        model: model.map(|m| m.id.to_string()),
        model_name: model.map(|m| m.name.to_string()),
        model_installed,
        profile: prof,
        ready: engine::installed() && model_installed,
    }
}

pub fn scan_hardware() -> Hardware {
    let server = engine::installed().then(engine::server_exe);
    let _ = paths::ensure_dirs();
    hw::scan(server.as_deref(), &paths::home())
}

/// A model counts as installed once its download was verified; the marker avoids re-hashing gigabytes per start.
fn marker(m: &Model) -> PathBuf {
    engine::model_path(m.file).with_extension("verified")
}

pub fn model_ready(m: &Model) -> bool {
    let path = engine::model_path(m.file);
    let Ok(meta) = std::fs::metadata(&path) else { return false };
    std::fs::read_to_string(marker(m)).map(|t| t.trim() == format!("{} {}", m.sha256, meta.len())).unwrap_or(false)
}

pub async fn install_engine(progress: download::Progress<'_>) -> Result<()> {
    paths::ensure_dirs()?;
    engine::install(progress).await
}

pub async fn install_model(id: &str, progress: download::Progress<'_>) -> Result<()> {
    let m = catalog::find(id).context("unknown model")?;
    paths::ensure_dirs()?;
    let path = engine::model_path(m.file);
    let need = m.size_mb + 512;
    let hw = scan_hardware();
    if !path.exists() && hw.disk_free_mb > 0 && hw.disk_free_mb < need {
        bail!("{} needs {:.1} GB of free disk space; {:.1} GB is free where the app keeps its files ({}).", m.name, need as f64 / 1024.0, hw.disk_free_mb as f64 / 1024.0, paths::home().display());
    }
    download::fetch(&m.url(), &path, m.sha256, progress).await?;
    let len = std::fs::metadata(&path)?.len();
    std::fs::write(marker(m), format!("{} {len}", m.sha256))?;
    install_bundled_profile(m)?;
    let mut s = Settings::load();
    s.model = Some(m.id.to_string());
    s.save()?;
    Ok(())
}

/// Ready-made refusal profiles shipped with the app, for exact model files (keyed by SHA-256 prefix).
fn bundled_profiles_dir() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [exe_dir.join("profiles"), exe_dir.join("..").join("..").join("assets").join("profiles")].into_iter().find(|d| d.exists())
}

pub fn install_bundled_profile(m: &Model) -> Result<Option<Profile>> {
    if let Some(p) = profile::for_model(m.sha256) {
        return Ok(Some(p));
    }
    let Some(dir) = bundled_profiles_dir() else { return Ok(None) };
    let key = &m.sha256[..16];
    let (json, adapter) = (dir.join(format!("{key}.json")), dir.join(format!("{key}.lora.gguf")));
    if !(json.exists() && adapter.exists()) {
        return Ok(None);
    }
    let mut p: Profile = serde_json::from_str(&std::fs::read_to_string(json)?)?;
    std::fs::create_dir_all(paths::profiles())?;
    std::fs::copy(&adapter, paths::profiles().join(&p.adapter))?;
    p.model_sha256 = m.sha256.to_string();
    profile::save(&p)?;
    Ok(Some(p))
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub device: Option<String>,
    pub full_gpu: bool,
    pub context: u32,
    pub slots: u32,
    pub note: String,
}

/// Chooses context size, cache slots and placement from the model and the GPU's free memory.
pub fn plan(m: &Model, hw: &Hardware, context_override: u32) -> Plan {
    let gpu = hw.best_gpu();
    let free = gpu.map(|g| g.free_mb).unwrap_or(0);
    let device = gpu.map(|g| g.device.clone()).filter(|d| !d.is_empty());
    let kv_mb = |tokens: u32| (tokens as u64 * m.kv_kb as u64) / 1024;
    let base = m.size_mb + catalog::COMPUTE_MB; // weights + compute buffers
    let options: &[(u32, u32)] = if context_override > 0 { &[] } else { &[(2, 16384), (2, 12288), (2, 8192), (1, 16384), (1, 12288), (1, 8192), (1, 6144)] };
    const MARGIN_MB: u64 = 150; // headroom so a small allocation elsewhere can't make the load fail
    for &(slots, ctx) in options {
        if free > 0 && base + kv_mb(ctx * slots) + MARGIN_MB <= free {
            let note = if slots == 2 {
                "Everything on the GPU, with a separate cache per mode: switching modes keeps both warm.".to_string()
            } else {
                "Everything on the GPU. One cache: switching modes mid-conversation re-reads the conversation once.".to_string()
            };
            return Plan { device, full_gpu: true, context: ctx, slots, note };
        }
    }
    let context = if context_override > 0 { context_override } else { 8192 };
    let note = if free == 0 {
        "No usable GPU found: running on the CPU.".to_string()
    } else {
        "Part of the model runs from system RAM (the engine places it automatically); expect slower replies.".to_string()
    };
    Plan { device, full_gpu: false, context, slots: 1, note }
}

/// A running engine with its guard and egress proxy.
pub struct Session {
    pub engine: Arc<Engine>,
    pub guard: Arc<Guard>,
    pub proxy: Proxy,
    pub model: &'static Model,
    pub profile: Option<Profile>,
    pub plan: Plan,
}

pub async fn start_session(approver: Option<Approver>, workspace: PathBuf) -> Result<Session> {
    let st = status();
    if !st.engine_installed {
        bail!("The engine is not installed yet. Run setup first.");
    }
    let m = st.model.as_deref().and_then(catalog::find).context("No model chosen yet. Run setup first.")?;
    if !model_ready(m) {
        bail!("{} is not downloaded yet. Run setup first.", m.name);
    }
    let settings = Settings::load();
    let hw = scan_hardware();
    let plan = plan(m, &hw, settings.context);
    let prof = profile::for_model(m.sha256).or_else(|| install_bundled_profile(m).ok().flatten());
    let engine = Engine::start(StartOptions {
        model: engine::model_path(m.file),
        adapters: prof.iter().map(|p| p.adapter_path()).collect(),
        device: plan.device.clone(),
        full_gpu: plan.full_gpu,
        context: plan.context,
        slots: plan.slots,
    })
    .await?;
    let guard = Guard::new(Policy {
        workspace,
        app_home: paths::home(),
        allowed_hosts: settings.allowed_hosts.iter().map(|h| h.to_lowercase()).collect(),
        blocked_hosts: settings.blocked_hosts.iter().map(|h| h.to_lowercase()).collect(),
        ..Default::default()
    });
    if let Some(a) = approver {
        guard.set_approver(a);
    }
    let proxy = proxy::start(guard.clone()).await?;
    Ok(Session { engine: Arc::new(engine), guard, proxy, model: m, profile: prof, plan })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hw::Gpu;

    #[test]
    fn plan_for_reference_laptop() {
        let m = catalog::find("qwen3-4b-2507").unwrap();
        let hw = Hardware { os: String::new(), cpu: String::new(), threads: 16, ram_mb: 15600, ram_free_mb: 8000, disk_free_mb: 10000,
            gpus: vec![Gpu { device: "Vulkan1".into(), name: "RTX 3050".into(), vram_mb: 3962, free_mb: 3359, integrated: false }] };
        let p = plan(m, &hw, 0);
        assert_eq!(p.device.as_deref(), Some("Vulkan1"));
        // measured: 8k context, one slot, fully on an RTX 3050 4 GB (3,094 MiB used)
        assert!(p.full_gpu && p.slots == 1 && p.context == 8192, "a 4 GB card holds the 4B model with one 8k cache: {p:?}");
        let big = Hardware { gpus: vec![Gpu { device: "CUDA0".into(), name: "RTX 4090".into(), vram_mb: 24000, free_mb: 23000, integrated: false }], ..hw };
        let p = plan(m, &big, 0);
        assert!(p.full_gpu && p.slots == 2 && p.context == 16384);
    }
}
