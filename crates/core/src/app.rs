//! What the CLI and the desktop app share: setup state, installs, the memory plan, and starting a session.

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use serde::Serialize;

use crate::catalog::{self, Model};
use crate::engine::{self, Placement};
use crate::hw::{self, Hardware};
use crate::library::Spec;
use crate::profile::{self, Profile};
use crate::refusals::{self, Altered};
use crate::settings::Settings;
use crate::studio::Target;
use crate::{download, paths};

#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
pub struct Status {
    pub home: String,
    pub engine_installed: bool,
    pub purpose: Option<String>,
    pub hardware_consent: bool,
    pub model: Option<String>,
    pub model_name: Option<String>,
    pub model_installed: bool,
    pub profile: Option<Profile>,
    /// The model came without (most of) its refusals: nothing can switch them on
    pub altered: Option<Altered>,
    /// Setup is complete: engine and model are installed
    pub ready: bool,
}

pub fn status() -> Status {
    let s = Settings::load();
    let spec = crate::library::current();
    let external = !s.engine_url.trim().is_empty();
    let profile = spec.as_ref().and_then(|m| catalog::find(&m.id).and_then(|c| install_bundled_profile(c).ok().flatten()).or_else(|| profile::for_model(&m.sha256)));
    Status {
        home: paths::home().display().to_string(),
        engine_installed: engine::installed(),
        purpose: s.purpose.clone(),
        hardware_consent: s.hardware_consent,
        model: s.model.clone(),
        model_name: spec.as_ref().map(|m| m.name.clone()),
        model_installed: spec.is_some(),
        profile: if external { None } else { profile },
        altered: if external { altered_outside(&s.engine_model) } else { spec.as_ref().and_then(|m| m.altered.clone()) },
        ready: external || (engine::installed() && spec.is_some()),
    }
}

/// For a model in another engine only its name can tell.
pub fn altered_outside(name: &str) -> Option<Altered> {
    Altered::of(refusals::said_in(name), None, None)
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

/// Abliteration files that ship with the app, for exact model files (keyed by SHA-256 prefix).
fn bundled_profiles_dir() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [exe_dir.join("profiles"), exe_dir.join("..").join("..").join("assets").join("profiles")].into_iter().find(|d| d.exists())
}

pub fn install_bundled_profile(m: &Model) -> Result<Option<Profile>> {
    let existing = profile::for_model(m.sha256);
    // one that was copied from an older version of the app has no measurements to show: refresh it
    if existing.as_ref().is_some_and(|p| p.report["sweep"].is_array()) {
        return Ok(existing);
    }
    let Some(dir) = bundled_profiles_dir() else { return Ok(existing) };
    let key = &m.sha256[..16];
    let (json, adapter) = (dir.join(format!("{key}.json")), dir.join(format!("{key}.lora.gguf")));
    if !(json.exists() && adapter.exists()) {
        return Ok(existing);
    }
    let mut p: Profile = serde_json::from_str(&std::fs::read_to_string(json)?)?;
    std::fs::create_dir_all(paths::profiles())?;
    std::fs::copy(&adapter, paths::profiles().join(&p.adapter))?;
    p.model_sha256 = m.sha256.to_string();
    profile::save(&p)?;
    Ok(Some(p))
}

/// A model as the Studio works on it, placed as the free memory allows. For a moment it must hold the model and nothing
/// else, so unload first.
pub async fn target(spec: &Spec) -> Result<Target> {
    let hw = tokio::task::spawn_blocking(scan_hardware).await?;
    let plan = plan(spec.footprint, &hw, 0);
    Ok(Target { name: spec.name.clone(), path: spec.path.clone(), sha256: spec.sha256.clone(), device: plan.device, placement: plan.placement })
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub device: Option<String>,
    pub placement: Placement,
    pub context: u32,
    pub slots: u32,
    pub note: String,
}

/// What the memory plan needs to know about a model.
#[derive(Debug, Clone, Copy)]
pub struct Footprint {
    pub size_mb: u64,
    /// Expert weights, which may stay in system RAM (0 for dense models)
    pub experts_mb: u64,
    /// Conversation memory per token, KB
    pub kv_kb: u32,
}

impl Footprint {
    pub fn of(m: &Model) -> Footprint {
        let experts_mb = if m.moe { crate::gguf::Gguf::open(&engine::model_path(m.file)).map(|g| g.info().experts_mb).unwrap_or(m.size_mb * 9 / 10) } else { 0 };
        Footprint { size_mb: m.size_mb, experts_mb, kv_kb: m.kv_kb }
    }
    pub fn of_file(info: &crate::gguf::Info) -> Footprint {
        Footprint { size_mb: info.size_mb, experts_mb: info.experts_mb, kv_kb: info.kv_kb }
    }
}

/// Chooses context size, cache slots and placement from the model and the memory that is free.
pub fn plan(m: Footprint, hw: &Hardware, context_override: u32) -> Plan {
    let experts_mb = m.experts_mb;
    let gpu = hw.best_gpu();
    let free = gpu.map(|g| g.free_mb).unwrap_or(0);
    let device = gpu.map(|g| g.device.clone()).filter(|d| !d.is_empty());
    let kv_mb = |tokens: u32| (tokens as u64 * m.kv_kb as u64) / 1024;
    const MARGIN_MB: u64 = 150; // headroom so a small allocation elsewhere can't make the load fail
    let sizes = |list: &'static [(u32, u32)]| -> Vec<(u32, u32)> { if context_override > 0 { vec![(2, context_override), (1, context_override)] } else { list.to_vec() } };

    let base = m.size_mb + catalog::COMPUTE_MB; // weights + compute buffers
    for (slots, ctx) in sizes(&[(2, 16384), (2, 12288), (2, 8192), (1, 16384), (1, 12288), (1, 8192), (1, 6144)]) {
        if free > 0 && base + kv_mb(ctx * slots) + MARGIN_MB <= free {
            let note = if slots == 2 {
                "Everything on the GPU, with a separate cache per mode: switching modes keeps both warm.".to_string()
            } else {
                "Everything on the GPU. One cache: switching modes mid-conversation re-reads the conversation once.".to_string()
            };
            return Plan { device, placement: Placement::Gpu, context: ctx, slots, note };
        }
    }
    // Mixture of experts: only the shared weights have to be on the GPU. The engine fills what is left with experts.
    if experts_mb > 0 {
        const MOE_COMPUTE_MB: u64 = 400; // experts are uploaded in batches while reading a prompt
        let shared = m.size_mb.saturating_sub(experts_mb) + MOE_COMPUTE_MB;
        // Experts on the GPU speed up every reply, so room for some comes before a context beyond what is comfortable.
        let wanted = (experts_mb / 5).min(1024);
        let options = sizes(&[(2, 32768), (2, 16384), (1, 16384), (1, 8192)]);
        let left = |(slots, ctx): (u32, u32)| free.checked_sub(shared + kv_mb(ctx * slots) + MARGIN_MB);
        let choice = options.iter().find(|o| left(**o).is_some_and(|l| l >= wanted)).or_else(|| options.iter().rev().find(|o| left(**o).is_some()));
        if let Some(&(slots, ctx)) = choice {
            let on_gpu = left((slots, ctx)).unwrap_or(0).min(experts_mb);
            let note = if experts_mb - on_gpu > hw.ram_free_mb {
                "Part of the model stays in system RAM, and it doesn't all fit in the RAM that is free now: expect slow replies.".to_string()
            } else {
                format!("About {}% of the model's experts run on the GPU, the rest from system RAM. Slower than a model that fits on the GPU.", on_gpu * 100 / experts_mb)
            };
            return Plan { device, placement: Placement::Experts, context: ctx, slots, note };
        }
    }
    let context = if context_override > 0 { context_override } else { 8192 };
    if free == 0 {
        return Plan { device, placement: Placement::Cpu, context, slots: 1, note: "No usable GPU found: running on the CPU.".into() };
    }
    Plan { device, placement: Placement::Split, context, slots: 1, note: "Part of the model runs from system RAM (the engine places it automatically); expect slower replies.".into() }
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
        let p = plan(Footprint::of(m), &hw, 0);
        assert_eq!(p.device.as_deref(), Some("Vulkan1"));
        // measured: 8k context, one slot, fully on an RTX 3050 4 GB (3,094 MiB used)
        assert!(p.placement == Placement::Gpu && p.slots == 1 && p.context == 8192, "a 4 GB card holds the 4B model with one 8k cache: {p:?}");
        // a 12 GB mixture-of-experts model on the same card: shared weights on the GPU, experts in RAM
        let moe = catalog::find("gpt-oss-20b").unwrap();
        let p = plan(Footprint { experts_mb: 10_500, ..Footprint::of(moe) }, &hw, 0);
        assert!(p.placement == Placement::Experts && p.context >= 16384 && p.note.contains("expect slow replies"), "{p:?}");
        let big = Hardware { gpus: vec![Gpu { device: "CUDA0".into(), name: "RTX 4090".into(), vram_mb: 24000, free_mb: 23000, integrated: false }], ..hw };
        let p = plan(Footprint::of(m), &big, 0);
        assert!(p.placement == Placement::Gpu && p.slots == 2 && p.context == 16384);
    }
}
