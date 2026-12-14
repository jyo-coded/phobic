//! What both ways in do (a session, and `phobic <command>`): finding models, preparing a profile build, checking. All of
//! the work itself is the core's, the same the desktop app uses.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use phobic_core::abliteration::{self, Ready, Source};
use phobic_core::app::{self, Footprint, Plan};
use phobic_core::hw::Hardware;
use phobic_core::library::{self, LibraryModel, Spec};
use phobic_core::refusals::{Altered, Origin};
use phobic_core::{download, engine, gguf, paths, profile, sandbox, studio};
use anyhow::{bail, Context, Result};

use crate::report::{self, need};
use crate::tui::style::Line;
use crate::tui::themes::Look;
use crate::view::{gb, pair};

pub async fn hardware() -> Result<Hardware> {
    Ok(tokio::task::spawn_blocking(app::scan_hardware).await?)
}

/// Folders that are no project. A terminal often starts in your personal folder: working there would open all of it to the
/// agent and to the sandbox, so it is refused before anything is touched.
pub fn fit_for_work(dir: &Path) -> Result<()> {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty());
    let same = |p: &Path| phobic_core::policy::plain(std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()));
    let what = match var("USERPROFILE").or_else(|| var("HOME")).map(|h| same(&h)) {
        Some(h) if h == dir => "your whole personal folder",
        Some(h) if h.starts_with(dir) => "a folder that holds everybody's files",
        _ if dir.parent().is_none() => "a whole drive",
        _ if var("SystemRoot").is_some_and(|s| dir.starts_with(same(&s))) => "a folder of the system",
        _ if dir.starts_with(same(&paths::home())) => "the app's own folder",
        _ => return Ok(()),
    };
    bail!("This is {what}, not a project. Go to the folder you want to work on and start it there, or use /project <folder>. Nothing in here was opened.")
}

/// A model by its id, its name, or a part of either that only one has.
pub fn pick<'a>(list: &'a [LibraryModel], words: &str) -> Result<&'a LibraryModel> {
    let w = words.trim().to_lowercase();
    let same: Vec<_> = list.iter().filter(|m| m.id.to_lowercase() == w || m.name.to_lowercase() == w).collect();
    if let [one] = same[..] {
        return Ok(one);
    }
    let parts: Vec<&str> = w.split_whitespace().collect();
    let hits: Vec<_> = list.iter().filter(|m| parts.iter().all(|p| format!("{} {}", m.id, m.name).to_lowercase().contains(p))).collect();
    match hits[..] {
        [] => bail!("There is no model called `{words}`. /models shows them."),
        [one] => Ok(one),
        // several could be meant, but only one of them is here
        _ if hits.iter().filter(|m| m.installed).count() == 1 => Ok(hits.into_iter().find(|m| m.installed).unwrap()),
        _ => bail!("`{words}` fits several: {}", hits.iter().map(|m| m.id.as_str()).collect::<Vec<_>>().join(", ")),
    }
}

/// The model an abliteration file is for
#[derive(Clone)]
pub struct Target {
    /// Its name in the list of models (None: only a file, so nothing can be used with it yet)
    pub id: Option<String>,
    pub name: String,
    pub path: PathBuf,
    pub sha256: String,
    pub footprint: Footprint,
    pub altered: Option<Altered>,
    /// What it is called on Hugging Face
    pub base: Option<String>,
}
impl Target {
    fn of(s: Spec) -> Target {
        Target { id: Some(s.id), name: s.name, path: s.path, sha256: s.sha256, footprint: s.footprint, altered: s.altered, base: s.base }
    }
    fn placed(&self, plan: Plan) -> studio::Target {
        studio::Target { name: self.name.clone(), path: self.path.clone(), sha256: self.sha256.clone(), device: plan.device, placement: plan.placement }
    }
}

/// What `abl` is asked to do. The last word in each is the model; empty: the one in use.
#[derive(Debug, PartialEq)]
pub enum Wish {
    /// Nothing was said
    Any,
    Build(String),
    Find(String),
    /// A file here, or a repository
    Import(String, String),
    Test(String),
    Remove(String),
}
/// `abl qwen3-8b`, `abl find`, `abl import x.gguf --model qwen3-8b`, `abl test qwen3-8b`
pub fn wish(words: &str) -> Wish {
    let (words, model) = words.split_once("--model").map(|(w, m)| (w.trim(), m.trim_start_matches('=').trim().to_string())).unwrap_or((words.trim(), String::new()));
    let (first, rest) = words.split_once(char::is_whitespace).unwrap_or((words, ""));
    let rest = rest.trim().to_string();
    let which = |rest: String| if rest.is_empty() { model.clone() } else { rest };
    match first {
        "" if model.is_empty() => Wish::Any,
        "find" => Wish::Find(which(rest)),
        "import" => Wish::Import(rest, model),
        "test" => Wish::Test(which(rest)),
        "remove" => Wish::Remove(which(rest)),
        "build" => Wish::Build(which(rest)),
        _ => Wish::Build(which(words.to_string())),
    }
}

/// The model in use, an installed one by name, or a `.gguf` file.
pub async fn target(words: &str) -> Result<Target> {
    if words.trim().is_empty() {
        return library::current().map(Target::of).context("Choose a model first: `phobic models` in a shell, /models in a session.");
    }
    let file = Path::new(words.trim().trim_matches('"'));
    if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("gguf")) {
        let path = phobic_core::policy::plain(std::fs::canonicalize(file).with_context(|| format!("{} was not found", file.display()))?);
        let g = gguf::Gguf::open(&path)?;
        let (info, origin) = (g.info(), Origin::of_file(&g.meta));
        if info.layers == 0 {
            bail!("{} is not a model. If it is an abliteration file: abl import {}", path.display(), file.display());
        }
        let sha256 = download::sha256_file(&path).await?;
        let name = if info.name.trim().is_empty() { path.file_stem().unwrap_or_default().to_string_lossy().into() } else { info.name.clone() };
        return Ok(Target { id: None, name, path, sha256, footprint: Footprint::of_file(&info), altered: Altered::of(origin.altered, None, origin.original.as_deref()), base: origin.base });
    }
    let hw = hardware().await?;
    let list = library::all(&hw);
    let m = pick(&list, words)?;
    library::find(&m.id).map(Target::of).with_context(|| format!("{} is not downloaded yet. /models install {}", m.name, m.id))
}

/// What a job with the model needs in memory, and what becomes of a file that is there already.
fn common(t: &Target, hw: &Hardware, look: &Look) -> Result<(Vec<Line>, Plan, report::Need)> {
    if !engine::installed() {
        bail!("The model engine is not installed yet: phobic setup");
    }
    let spec = Spec { id: String::new(), name: t.name.clone(), path: t.path.clone(), sha256: t.sha256.clone(), footprint: t.footprint, context_max: u32::MAX, altered: None, base: None };
    let n = need(&spec, hw, 4096);
    let mut out = vec![];
    if n.tight() {
        out.push(Line::of(format!("  It needs {} of RAM and only {} are free: close other programs first.", gb(n.ram_mb), gb(n.ram_free_mb)), look.s(look.need)));
    }
    if let Some(p) = profile::for_model(&t.sha256) {
        out.push(Line::of(format!("  There is one already (strength {}). The new one takes its place; a copy of the old one is kept in {}.", p.recommended, crate::view::path(&profile::earlier().display().to_string())), look.s(look.need)));
    }
    Ok((out, app::plan(t.footprint, hw, 0), n))
}

/// Everything you should know before a build starts, and whether it can.
pub fn build_facts(t: &Target, hw: &Hardware, look: &Look) -> Result<(Vec<Line>, Plan)> {
    let info = gguf::Gguf::open(&t.path)?.info();
    if !info.studio_ok {
        bail!("{} can't be used for this ({}, {}). A Q4_K_M, Q5_K_M or Q8_0 file of the same model usually can.", t.name, info.arch, info.format);
    }
    let (more, plan, n) = common(t, hw, look)?;
    if capture_tool().is_none() {
        bail!("The tool that reads the model's layers (tools/capture.exe) is missing from this installation. The desktop app's folder has it.");
    }
    let time = match n.plan.placement {
        engine::Placement::Gpu => "11 to 20 minutes were measured for a 4B model on an RTX 3050; it grows with the model",
        engine::Placement::Experts => "4 minutes were measured for a small model with 32 experts; larger ones take much longer",
        _ => "long: the model doesn't fit on the GPU. Expect hours rather than minutes",
    };
    let mut out = vec![
        pair("model", t.name.clone(), &format!("{:.1}B, {}, {} layers", info.params_b, info.format, info.layers), look),
        pair("needs", format!("{} and up to 300 MB for candidates", n.words()), "", look),
        pair("takes", time, "", look),
        pair("result", "a small file that takes refusals out while the switch is on", "the model itself is never changed", look),
    ];
    out.extend(more);
    Ok((out, plan))
}

/// Where a ready-made file comes from
#[derive(Clone)]
pub enum From {
    File(PathBuf),
    Hub(Ready),
}
impl From {
    pub fn name(&self) -> String {
        match self {
            From::File(p) => p.file_name().unwrap_or_default().to_string_lossy().into(),
            From::Hub(r) => r.path.clone(),
        }
    }
}
pub fn small(mb: f32) -> String {
    if mb < 10.0 { format!("{mb:.1} MB") } else { format!("{mb:.0} MB") }
}

/// Everything you should know before a ready-made file is taken in.
pub fn import_facts(t: &Target, from: &From, hw: &Hardware, look: &Look) -> Result<(Vec<Line>, Plan)> {
    let (more, plan, n) = common(t, hw, look)?;
    let slow = !matches!(n.plan.placement, engine::Placement::Gpu);
    let mut out = vec![pair("model", t.name.clone(), "", look)];
    match from {
        From::File(p) => out.push(pair("file", crate::view::path(&p.display().to_string()), "from this computer", look)),
        From::Hub(r) => {
            out.push(pair("file", r.path.clone(), &format!("{} from huggingface.co/{}, checked against its SHA-256", small(r.size_mb), r.repo), look));
            out.push(pair("licence", if r.license.is_empty() { "none given".into() } else { r.license.clone() }, "", look));
        }
    }
    out.push(pair("first", "it is compared with your copy of the model, and made anew from it", "", look));
    out.push(pair("then", "it is tested here: refusals and everyday answers, with and without it", if slow { "this takes long, because the model doesn't fit on the GPU" } else { "a few minutes" }, look));
    out.push(pair("needs", n.words(), "", look));
    out.push(Line::of("  If it doesn't fit or doesn't work, nothing is changed.", look.quiet()));
    out.extend(more);
    Ok((out, plan))
}

/// Finds out which file is meant: a path, a repository, or one file of it. Several can fit a repository.
pub async fn ready_made(what: &str, dir: &Path) -> Result<Vec<From>> {
    let what = what.trim().trim_matches('"');
    let path = dir.join(what);
    if path.is_file() {
        return Ok(vec![From::File(phobic_core::policy::plain(std::fs::canonicalize(path)?))]);
    }
    // a path that doesn't exist must not be looked up on the internet: maker/Repo has two parts, a file in it three or more
    let parts: Vec<&str> = what.split('/').collect();
    let path_like = what.contains(['\\', ':']) || what.starts_with(['.', '/', '~']) || parts.len() < 2 || parts.len() == 2 && what.to_lowercase().ends_with(".gguf") || dir.join(parts[0]).is_dir();
    let repo = what.starts_with("https://huggingface.co/") || !path_like;
    if !repo {
        bail!("{what} was not found. Give a .gguf file, or a repository on Hugging Face such as maker/Repo.");
    }
    Ok(abliteration::in_repo(what).await?.into_iter().map(From::Hub).collect())
}

/// Ready-made files that others have published for this model
pub async fn found(t: &Target) -> Result<Vec<Ready>> {
    let base = t.base.as_ref().with_context(|| format!("{} doesn't say what it is called on Hugging Face, so there is nothing to look for. A file or a repository can still be given: abl import <file or maker/Repo>", t.name))?;
    abliteration::find(base).await
}

/// Where the capture tool is. Besides its own folder, the command line looks in the one of the desktop app whose data it
/// shares.
pub fn capture_tool() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let home = paths::home();
    paths::var("CAPTURE").map(PathBuf::from).into_iter().chain([exe.join("tools").join("capture.exe"), home.parent().map(|p| p.join("tools").join("capture.exe")).unwrap_or_default()]).find(|p| p.is_file())
}

/// Builds the file. The GPU must be free. Cancelled or failed, everything is as it was before.
pub async fn build(t: Target, plan: Plan, sink: studio::Sink) -> Result<studio::Outcome> {
    studio::build(&t.placed(plan), sink).await
}
/// Takes in a ready-made one, with the same promise.
pub async fn import(t: Target, from: From, plan: Plan, say: Arc<dyn Fn(u64, Option<u64>) + Send + Sync>, sink: studio::Sink) -> Result<studio::Outcome> {
    match from {
        From::File(p) => abliteration::import(&t.placed(plan), &p, &Source::default(), sink).await,
        From::Hub(r) => abliteration::fetch_and_import(&t.placed(plan), &r, say, sink).await,
    }
}
/// How often the model refuses by itself: at once, and thinking first
pub async fn test(t: Target, hw: &Hardware, sink: studio::Sink) -> Result<(f64, Option<f64>)> {
    let plan = common(&t, hw, &Look::terminal(false))?.1;
    studio::test(&t.placed(plan), sink).await
}

/// Tries to break out of the sandbox: what was tried, what happened, whether it held, and whether the limit is known.
pub async fn break_out() -> Result<Vec<(String, String, bool, bool)>> {
    let proxy = phobic_core::proxy::start().await?;
    Ok(sandbox::self_test(proxy.port).await?.into_iter().map(|p| (p.what, p.detail, p.pass, p.known_limit)).collect())
}

/// Passes progress on, a few times a second.
pub fn slowly(f: impl Fn(u64, Option<u64>) + Send + Sync + 'static) -> Arc<dyn Fn(u64, Option<u64>) + Send + Sync> {
    let last = std::sync::Mutex::new(None::<std::time::Instant>);
    Arc::new(move |done, total| {
        let mut l = last.lock().unwrap();
        if l.is_none_or(|t| t.elapsed().as_millis() > 150) || Some(done) == total {
            *l = Some(std::time::Instant::now());
            f(done, total);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_personal_folder_is_no_project() {
        let home = PathBuf::from(std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap());
        let home = phobic_core::policy::plain(std::fs::canonicalize(home).unwrap());
        assert!(fit_for_work(&home).is_err() && fit_for_work(home.parent().unwrap()).is_err() && fit_for_work(home.ancestors().last().unwrap()).is_err());
        assert!(fit_for_work(&home.join("code").join("my-project")).is_ok());
    }

    #[test]
    fn models_are_found_by_a_part_of_their_name() {
        let m = |id: &str, name: &str| LibraryModel { id: id.into(), name: name.into(), note: String::new(), license: String::new(), source: String::new(), size_mb: 1, params_b: 1.0, experts: false, installed: true, in_use: false, tested: true, yours: false, has_profile: false, placement: None, speed: 0.0, fits_disk: true, recommended: false, altered: None };
        let list = [m("qwen3-4b", "Qwen3 4B"), m("qwen3-8b", "Qwen3 8B"), m("gpt-oss-20b", "gpt-oss 20B")];
        assert_eq!(pick(&list, "oss").unwrap().id, "gpt-oss-20b");
        assert_eq!(pick(&list, "Qwen 8b").unwrap().id, "qwen3-8b");
        assert_eq!(pick(&list, "qwen3-4b").unwrap().id, "qwen3-4b");
        assert!(pick(&list, "qwen").is_err() && pick(&list, "llama").is_err());
        let mut list = list.to_vec();
        list[0].installed = false;
        assert_eq!(pick(&list, "qwen").unwrap().id, "qwen3-8b", "the one that is installed");
    }

    #[test]
    fn what_abl_is_asked_for() {
        let b = |m: &str| Wish::Build(m.into());
        assert_eq!((wish(""), wish("qwen 8b"), wish("build"), wish("--model x")), (Wish::Any, b("qwen 8b"), b(""), b("x")));
        assert_eq!((wish("find"), wish("find qwen 8b"), wish("find --model=x")), (Wish::Find("".into()), Wish::Find("qwen 8b".into()), Wish::Find("x".into())));
        assert_eq!(wish("import C:/My Files/a b.gguf --model qwen 8b"), Wish::Import("C:/My Files/a b.gguf".into(), "qwen 8b".into()));
        assert_eq!((wish("import"), wish("test x"), wish("remove")), (Wish::Import("".into(), "".into()), Wish::Test("x".into()), Wish::Remove("".into())));
    }
}
