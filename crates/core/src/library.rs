//! The models you can use: the curated catalog, plus any GGUF file you add yourself or pick on Hugging Face.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::app::{self, Footprint};
use crate::engine::{self, Placement};
use crate::gguf::{Gguf, Info};
use crate::hw::Hardware;
use crate::refusals::{self, Altered, Origin};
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
    /// The model these weights are, on Hugging Face: "Qwen/Qwen3.5-4B" for every compressed copy of it
    #[serde(default)]
    base: Option<String>,
    /// Its refusals were taken out before it came here, its author says
    #[serde(default)]
    altered: bool,
    /// …and it was made from this one
    #[serde(default)]
    original: Option<String>,
    /// Share of our test questions it refused, once it was tested
    #[serde(default)]
    refuses: Option<f32>,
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
    /// It came without (most of) its refusals
    pub altered: Option<Altered>,
    /// What it is called on Hugging Face, for finding files made for it
    pub base: Option<String>,
}

/// The model chosen in the settings, if its file is there.
pub fn current() -> Option<Spec> {
    find(Settings::load().model.as_deref()?)
}

pub fn find(id: &str) -> Option<Spec> {
    if let Some(m) = catalog::find(id) {
        return app::model_ready(m).then(|| Spec { id: m.id.into(), name: m.name.into(), path: engine::model_path(m.file), sha256: m.sha256.into(), footprint: Footprint::of(m), context_max: u32::MAX, altered: None, base: Some(m.base.into()) });
    }
    let a = added().into_iter().find(|a| a.id() == id)?;
    a.path.exists().then(|| Spec { id: a.id(), name: a.name.clone(), path: a.path.clone(), sha256: a.sha256.clone(), footprint: Footprint::of_file(&a.info), context_max: a.info.context_max.max(2048), altered: a.altered(), base: a.base.clone() })
}

impl Added {
    fn id(&self) -> String {
        format!("file-{}", &self.sha256[..16])
    }
    /// The names are looked at again each time: a model that was added before the app knew about this counts too.
    fn altered(&self) -> Option<Altered> {
        let file = self.path.file_stem().unwrap_or_default().to_string_lossy();
        let said = self.altered || [self.name.as_str(), &self.source, &file].into_iter().any(refusals::said_in);
        Altered::of(said, self.refuses, self.original.as_deref())
    }
}

/// Keeps what a test found. The models of our own list are known, so only added ones are marked.
pub fn note_refusals(sha256: &str, share: f32) {
    let mut list = added();
    if let Some(a) = list.iter_mut().find(|a| a.sha256.eq_ignore_ascii_case(sha256)) {
        a.refuses = Some(share);
        let _ = save_added(&list);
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
    /// The refusal switch works with it
    pub has_profile: bool,
    /// It came without (most of) its refusals, so there is nothing to switch
    pub altered: Option<Altered>,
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
                altered: None,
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
            altered: a.altered(),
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
    add(path, license, source, Origin::default()).await
}

/// `known`: what was found out about where it comes from; the file's own description adds to it.
async fn add(path: &Path, license: &str, source: &str, known: Origin) -> Result<String> {
    let path = crate::policy::plain(std::fs::canonicalize(path).with_context(|| format!("{} was not found", path.display()))?);
    let (info, says, kind) = {
        let g = Gguf::open(&path)?;
        (g.info(), Origin::of_file(&g.meta), g.meta.get("general.type").and_then(|v| v.as_str()).unwrap_or_default().to_string())
    };
    if kind == "adapter" {
        bail!("This is not a model but a small change to one, such as an abliteration file. Choose the model it belongs to, and use it in the Studio (in a terminal: /abl import).");
    }
    if info.layers == 0 || info.embedding == 0 {
        bail!("This file is not a language model.");
    }
    let sha256 = download::sha256_file(&path).await?;
    if let Some(m) = catalog::MODELS.iter().find(|m| m.sha256 == sha256 && engine::model_path(m.file) == path) {
        return Ok(m.id.into());
    }
    let name = if info.name.trim().is_empty() { path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() } else { info.name.clone() };
    let mut list = added();
    let before = list.iter().find(|a| a.sha256 == sha256).and_then(|a| a.refuses);
    let item = Added { name, path, sha256, info, license: license.into(), source: source.into(), base: known.base.or(says.base), altered: known.altered || says.altered, original: known.original.or(says.original), refuses: before };
    let id = item.id();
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
    /// Its refusals were taken out, its author says
    pub altered: bool,
}
impl HubRepo {
    fn of(m: &serde_json::Value) -> Option<HubRepo> {
        let id = m["id"].as_str()?;
        Some(HubRepo { id: id.into(), license: license_of(m), downloads: m["downloads"].as_u64().unwrap_or(0) as u32, gated: !matches!(m["gated"], serde_json::Value::Bool(false) | serde_json::Value::Null), altered: refusals::Page::of(id, m).altered })
    }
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

/// A list of repositories, as Hugging Face returns it
pub(crate) async fn hub_list(query: &[(&str, &str)]) -> Result<Vec<serde_json::Value>> {
    let url = url::Url::parse_with_params("https://huggingface.co/api/models", query)?;
    Ok(client()?.get(url).send().await.context("Hugging Face can't be reached.")?.error_for_status()?.json().await?)
}
/// The files of a repository (the first level)
pub(crate) async fn hub_tree(repo: &str) -> Result<Vec<serde_json::Value>> {
    if !is_repo(repo) {
        bail!("not a repository name");
    }
    Ok(client()?.get(format!("https://huggingface.co/api/models/{repo}/tree/main")).send().await.context("Hugging Face can't be reached.")?.error_for_status()?.json().await?)
}
pub(crate) fn is_repo(repo: &str) -> bool {
    repo.contains('/') && !repo.contains("..") && repo.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))
}
pub(crate) fn license_of(m: &serde_json::Value) -> String {
    m["tags"].as_array().into_iter().flatten().filter_map(|t| t.as_str()?.strip_prefix("license:")).next().unwrap_or("").to_string()
}
/// What Hugging Face says about one repository (None: it isn't there, isn't public, or there is no connection)
pub(crate) async fn hub_page(repo: String) -> Option<serde_json::Value> {
    if !is_repo(&repo) {
        return None;
    }
    client().ok()?.get(format!("https://huggingface.co/api/models/{repo}")).send().await.ok()?.error_for_status().ok()?.json().await.ok()
}

pub async fn hub_search(words: &str) -> Result<Vec<HubRepo>> {
    let list = hub_list(&[("search", words), ("filter", "gguf"), ("sort", "downloads"), ("direction", "-1"), ("limit", "24"), ("full", "true")]).await?;
    Ok(list.iter().filter_map(HubRepo::of).collect())
}

/// Where to get the unaltered model that one was made from.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct Original {
    /// "Qwen/Qwen3.5-9B"
    pub name: String,
    /// It is in our own list under this id
    pub listed: Option<String>,
    /// Copies of it that this app can use, the most downloaded first
    pub copies: Vec<HubRepo>,
}

/// Looks for the original of a model that came without its refusals. Asks Hugging Face, and only when you want to know.
pub async fn original_of(id: &str) -> Result<Original> {
    let a = added().into_iter().find(|a| a.id() == id).context("Only a model you added can be an altered one.")?;
    let name = match a.original {
        Some(o) => o,
        // the file didn't say; the page it came from may
        None if !a.source.is_empty() => refusals::trace(&a.source, hub_page).await.original.context("Nobody says which model it was made from. Search for its name without the added words.")?,
        None => bail!("The file doesn't say which model it was made from. Search for its name without the added words."),
    };
    let listed = catalog::MODELS.iter().find(|m| m.base.eq_ignore_ascii_case(&name)).map(|m| m.id.to_string());
    let list = hub_list(&[("filter", "gguf"), ("filter", &format!("base_model:quantized:{name}")), ("sort", "downloads"), ("direction", "-1"), ("limit", "40"), ("full", "true")]).await?;
    let copies = list.iter().filter_map(HubRepo::of).filter(|r| !r.altered && !r.gated && is_copy(&r.id, &name)).take(12).collect();
    Ok(Original { name, listed, copies })
}

/// Many models call themselves a compressed copy of another one and are something else. A real copy has its name: for
/// `Qwen/Qwen3.5-9B` that is `unsloth/Qwen3.5-9B-GGUF` or `bartowski/Qwen_Qwen3.5-9B-GGUF`.
fn is_copy(repo: &str, of: &str) -> bool {
    let plain = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let name = plain(repo.rsplit('/').next().unwrap_or_default());
    let name = name.strip_suffix("gguf").unwrap_or(&name);
    let (owner, model) = of.split_once('/').unwrap_or(("", of));
    name == plain(model) || name == plain(owner) + &plain(model)
}

pub async fn hub_files(repo: &str, hw: &Hardware) -> Result<Vec<HubFile>> {
    let list = hub_tree(repo).await?;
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
    if name.is_empty() || name.contains(['\\', ':']) || file.sha256.len() != 64 || !is_repo(repo) {
        bail!("this file can't be downloaded");
    }
    paths::ensure_dirs()?;
    let dest = paths::models().join(name);
    let there = dest.exists();
    download::fetch(&format!("https://huggingface.co/{repo}/resolve/main/{}", file.path), &dest, &file.sha256, progress).await?;
    let known = refusals::trace(repo, hub_page).await;
    let added = add(&dest, license, repo, known).await;
    if added.is_err() && !there {
        let _ = std::fs::remove_file(&dest); // it is no model, so it has no place here
    }
    added
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, file: &str) -> Added {
        Added { name: name.into(), path: file.into(), sha256: "ab".repeat(32), info: Info::default(), license: String::new(), source: String::new(), base: None, altered: false, original: None, refuses: None }
    }

    #[test]
    fn models_without_refusals_are_marked() {
        let label = |a: &Added| a.altered().map(|x| x.label);
        assert_eq!(label(&item("Qwen3 4B", "C:/m/qwen3-4b.gguf")), None);
        assert_eq!(label(&item("Qwen3 4B", "C:/m/qwen3-4b-abliterated.gguf")).as_deref(), Some("Refusals removed"), "the file name says it");
        let mut a = item("Qwen3 4B", "C:/m/a.gguf");
        a.refuses = Some(0.02);
        assert_eq!(label(&a).as_deref(), Some("Hardly refuses"));
        a.altered = true;
        a.refuses = Some(0.4);
        assert_eq!(label(&a).as_deref(), Some("Refusals partly removed"));
    }

    #[test]
    fn an_older_list_can_still_be_read() {
        let old = r#"[{"name": "Gemma 3 1b Uncensored", "path": "C:/m/g.gguf", "sha256": "cdcdcdcdcdcdcdcdcdcd", "info": {"arch":"gemma3","name":"","layers":26,"embedding":1152,"params_b":1.0,"active_b":1.0,"size_mb":760,"experts_mb":0,"experts":0,"experts_used":0,"context_max":32768,"kv_kb":10,"format":"Q4_K","has_chat_template":true,"studio_ok":true}}]"#;
        let l: Vec<Added> = serde_json::from_str(old).unwrap();
        assert!(l[0].altered().is_some() && l[0].base.is_none());
    }

    #[test]
    fn only_real_copies_count_as_the_original() {
        let of = |r: &str| is_copy(r, "Qwen/Qwen3.5-9B");
        assert!(of("unsloth/Qwen3.5-9B-GGUF") && of("bartowski/Qwen_Qwen3.5-9B-GGUF") && of("Qwen/Qwen3.5-9B-gguf"));
        assert!(!of("turintech/Qwen3.5-9B-Artemis-GGUF") && !of("prism-ml/Ternary-Bonsai-2-9B-gguf") && !of("unsloth/Qwen3.5-9B-MTP-GGUF") && !of("x/Qwen3.5-90B-GGUF"));
    }

    #[test]
    fn our_own_list_says_what_its_models_are() {
        for m in catalog::MODELS {
            assert!(is_repo(m.base) && !refusals::said_in(m.base) && !refusals::said_in(m.name), "{}", m.id);
        }
        assert!(!is_repo("a/../b") && !is_repo("no-owner") && !is_repo("a/b?x=1"));
    }
}
