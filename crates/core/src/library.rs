//! The models you can use: the curated catalog, plus any GGUF file you add yourself or pick on Hugging Face.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::app::{self, Footprint};
use crate::engine::{self, Placement};
use crate::gguf::{Gguf, Info};
use crate::hw::Hardware;
use crate::settings::Settings;
use crate::{catalog, download, paths, profile};

/// A model file you added.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Added {
    name: String,
    path: PathBuf,
    sha256: String,
    info: Info,
    #[serde(default)]
    license: String,
    /// Hugging Face repository, empty for a file from this computer
    #[serde(default)]
    source: String,
}

fn list_file() -> PathBuf {
    paths::home().join("library.json")
}
fn added() -> Vec<Added> {
    std::fs::read_to_string(list_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}
fn save_added(list: &[Added]) -> Result<()> {
    paths::ensure_dirs()?;
    let tmp = list_file().with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(list)?)?;
    Ok(std::fs::rename(tmp, list_file())?)
}

/// What the engine needs to start a model.
#[derive(Debug, Clone)]
pub struct Spec {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub sha256: String,
    pub footprint: Footprint,
    pub context_max: u32,
}

/// The model chosen in the settings, if its file is there.
pub fn current() -> Option<Spec> {
    find(Settings::load().model.as_deref()?)
}

pub fn find(id: &str) -> Option<Spec> {
    if let Some(m) = catalog::find(id) {
        return app::model_ready(m).then(|| Spec { id: m.id.into(), name: m.name.into(), path: engine::model_path(m.file), sha256: m.sha256.into(), footprint: Footprint::of(m), context_max: u32::MAX });
    }
    let a = added().into_iter().find(|a| a.id() == id)?;
    a.path.exists().then(|| Spec { id: a.id(), name: a.name.clone(), path: a.path.clone(), sha256: a.sha256.clone(), footprint: Footprint::of_file(&a.info), context_max: a.info.context_max.max(2048) })
}

impl Added {
    fn id(&self) -> String {
        format!("file-{}", &self.sha256[..16])
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct LibraryModel {
    pub id: String,
    pub name: String,
    pub note: String,
    pub license: String,
    pub source: String,
    pub size_mb: u32,
    pub params_b: f32,
    pub experts: bool,
    pub installed: bool,
    pub in_use: bool,
    /// Run end to end by us on a reference computer
    pub tested: bool,
    /// You added it
    pub yours: bool,
    pub has_profile: bool,
    /// None: this computer doesn't have enough memory
    pub placement: Option<Placement>,
    /// Rough estimate, tokens per second
    pub speed: f32,
    pub fits_disk: bool,
    /// The best choice for this computer and purpose
    pub recommended: bool,
}

pub fn all(hw: &Hardware) -> Vec<LibraryModel> {
    let s = Settings::load();
    let fits = catalog::recommend(hw, s.purpose.as_deref().unwrap_or("coding"));
    let best = fits.first().map(|f| f.model.id);
    let mut order: Vec<&catalog::Model> = fits.iter().filter_map(|f| catalog::find(f.model.id)).collect();
    order.extend(catalog::MODELS.iter().filter(|m| !fits.iter().any(|f| f.model.id == m.id)));
    let mut out: Vec<LibraryModel> = order
        .into_iter()
        .map(|m| {
            let fit = fits.iter().find(|f| f.model.id == m.id);
            LibraryModel {
                id: m.id.into(),
                name: m.name.into(),
                note: m.note.into(),
                license: m.license.into(),
                source: m.repo.into(),
                size_mb: m.size_mb as u32,
                params_b: m.params_b,
                experts: m.moe,
                installed: app::model_ready(m),
                in_use: s.model.as_deref() == Some(m.id),
                tested: m.tested,
                yours: false,
                has_profile: profile::for_model(m.sha256).is_some(),
                placement: fit.map(|f| match f.placement.as_str() {
                    "gpu" => Placement::Gpu,
                    "split" if m.moe => Placement::Experts,
                    "split" => Placement::Split,
                    _ => Placement::Cpu,
                }),
                speed: fit.map(|f| f.est_tokens_per_s).unwrap_or(0.0),
                fits_disk: hw.disk_free_mb > m.size_mb + 1024,
                recommended: best == Some(m.id),
            }
        })
        .collect();
    for a in added() {
        let plan = app::plan(Footprint::of_file(&a.info), hw, 0);
        let enough = hw.ram_mb + hw.best_gpu().map(|g| g.vram_mb).unwrap_or(0) > a.info.size_mb + 4096;
        out.push(LibraryModel {
            id: a.id(),
            name: a.name.clone(),
            note: format!("{} layers, {}{}", a.info.layers, a.info.format, if a.info.has_chat_template { "" } else { ". It has no chat template, so it may not follow instructions" }),
            license: a.license.clone(),
            source: a.source.clone(),
            size_mb: a.info.size_mb as u32,
            params_b: a.info.params_b,
            experts: a.info.experts > 0,
            installed: a.path.exists(),
            in_use: s.model.as_deref() == Some(a.id().as_str()),
            tested: false,
            yours: true,
            has_profile: profile::for_model(&a.sha256).is_some(),
            placement: enough.then_some(plan.placement),
            speed: 0.0,
            fits_disk: true,
            recommended: false,
        });
    }
    out
}

pub fn choose(id: &str) -> Result<Spec> {
    let spec = find(id).context("That model is not installed.")?;
    let mut s = Settings::load();
    s.model = Some(id.into());
    s.save()?;
    Ok(spec)
}

/// Adds a model file from this computer. It stays where it is.
pub async fn add_file(path: &Path, license: &str, source: &str) -> Result<String> {
    let path = crate::policy::plain(std::fs::canonicalize(path)?);
    let info = Gguf::open(&path)?.info();
    if info.layers == 0 || info.embedding == 0 {
        bail!("This file is not a language model.");
    }
    let sha256 = download::sha256_file(&path).await?;
    if let Some(m) = catalog::MODELS.iter().find(|m| m.sha256 == sha256 && engine::model_path(m.file) == path) {
        return Ok(m.id.into());
    }
    let name = if info.name.trim().is_empty() { path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() } else { info.name.clone() };
    let item = Added { name, path, sha256, info, license: license.into(), source: source.into() };
    let id = item.id();
    let mut list = added();
    list.retain(|a| a.id() != id);
    list.push(item);
    save_added(&list)?;
    Ok(id)
}

/// Removes a model. Files the app downloaded are deleted; a file of yours is only taken off the list.
pub fn remove(id: &str) -> Result<()> {
    if let Some(m) = catalog::find(id) {
        let p = engine::model_path(m.file);
        let _ = std::fs::remove_file(p.with_extension("verified"));
        if p.exists() {
            std::fs::remove_file(p)?;
        }
    } else {
        let mut list = added();
        if let Some(a) = list.iter().find(|a| a.id() == id) {
            if a.path.starts_with(paths::models()) && a.path.exists() {
                std::fs::remove_file(&a.path)?;
            }
        }
        list.retain(|a| a.id() != id);
        save_added(&list)?;
    }
    let mut s = Settings::load();
    if s.model.as_deref() == Some(id) {
        s.model = None;
        s.save()?;
    }
    Ok(())
}

// -------------------------------------------------------------------- Hugging Face

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct HubRepo {
    pub id: String,
    pub license: String,
    pub downloads: u32,
    /// You have to accept the author's terms on the website first
    pub gated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct HubFile {
    pub path: String,
    pub size_mb: u32,
    pub sha256: String,
    pub placement: Option<Placement>,
    pub fits_disk: bool,
}

fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder().user_agent("local-coding-agent/0.1").timeout(std::time::Duration::from_secs(20)).build()?)
}

pub async fn hub_search(words: &str) -> Result<Vec<HubRepo>> {
    let url = url::Url::parse_with_params("https://huggingface.co/api/models", [("search", words), ("filter", "gguf"), ("sort", "downloads"), ("direction", "-1"), ("limit", "24"), ("full", "true")])?;
    let list: Vec<serde_json::Value> = client()?.get(url).send().await.context("Hugging Face can't be reached.")?.error_for_status()?.json().await?;
    Ok(list
        .into_iter()
        .filter_map(|m| {
            let license = m["tags"].as_array()?.iter().filter_map(|t| t.as_str()?.strip_prefix("license:")).next().unwrap_or("").to_string();
            Some(HubRepo { id: m["id"].as_str()?.into(), license, downloads: m["downloads"].as_u64().unwrap_or(0) as u32, gated: !matches!(m["gated"], serde_json::Value::Bool(false) | serde_json::Value::Null) })
        })
        .collect())
}

pub async fn hub_files(repo: &str, hw: &Hardware) -> Result<Vec<HubFile>> {
    if !repo.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c)) || repo.contains("..") {
        bail!("not a repository name");
    }
    let list: Vec<serde_json::Value> = client()?.get(format!("https://huggingface.co/api/models/{repo}/tree/main")).send().await?.error_for_status()?.json().await?;
    let mut out: Vec<HubFile> = list
        .into_iter()
        .filter_map(|f| {
            let path = f["path"].as_str()?.to_string();
            let lower = path.to_lowercase();
            // parts of split models, image projectors and calibration data can't be used on their own
            if !lower.ends_with(".gguf") || lower.contains("-of-") || lower.contains("mmproj") || lower.contains("imatrix") {
                return None;
            }
            let size_mb = f["size"].as_u64()? / 1_048_576;
            let need = size_mb + 800;
            let placement = match hw.best_gpu() {
                Some(g) if g.free_mb > need => Some(Placement::Gpu),
                Some(g) if g.free_mb + hw.ram_mb.saturating_sub(6144) > need => Some(Placement::Split),
                _ if hw.ram_mb.saturating_sub(6144) > need => Some(Placement::Cpu),
                _ => None,
            };
            Some(HubFile { path, size_mb: size_mb as u32, sha256: f["lfs"]["oid"].as_str()?.into(), placement, fits_disk: hw.disk_free_mb > size_mb + 1024 })
        })
        .collect();
    out.sort_by_key(|f| f.size_mb);
    Ok(out)
}

/// Downloads a file, checks it against the hash Hugging Face publishes, and adds it.
pub async fn hub_install(repo: &str, file: &HubFile, license: &str, progress: download::Progress<'_>) -> Result<String> {
    let name = file.path.rsplit('/').next().unwrap_or_default();
    if name.is_empty() || name.contains(['\\', ':']) || file.sha256.len() != 64 {
        bail!("this file can't be downloaded");
    }
    paths::ensure_dirs()?;
    let dest = paths::models().join(name);
    download::fetch(&format!("https://huggingface.co/{repo}/resolve/main/{}", file.path), &dest, &file.sha256, progress).await?;
    add_file(&dest, license, repo).await
}
