//! What both ways in do (a session, and `agent <command>`): finding models, preparing a profile build, checking. All of
//! the work itself is the core's, the same the desktop app uses.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentcore::app::{self, Footprint, Plan};
use agentcore::hw::Hardware;
use agentcore::library::{self, LibraryModel, Spec};
use agentcore::{download, engine, gguf, paths, profile, sandbox, studio};
use anyhow::{bail, Context, Result};

use crate::report::need;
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
    let same = |p: &Path| agentcore::policy::plain(std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()));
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

/// The model a refusal profile is built for
#[derive(Clone)]
pub struct Target {
    pub name: String,
    pub path: PathBuf,
    pub sha256: String,
    pub footprint: Footprint,
    /// It is in the list of models, so the profile can be used at once
    pub listed: bool,
}
impl Target {
    fn of(s: Spec) -> Target {
        Target { name: s.name, path: s.path, sha256: s.sha256, footprint: s.footprint, listed: true }
    }
}

/// The model in use, an installed one by name, or a `.gguf` file.
pub async fn target(words: &str) -> Result<Target> {
    if words.trim().is_empty() {
        return library::current().map(Target::of).context("Choose a model first: `agent models` in a shell, /models in a session.");
    }
    let file = Path::new(words.trim().trim_matches('"'));
    if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("gguf")) {
        let path = agentcore::policy::plain(std::fs::canonicalize(file).with_context(|| format!("{} was not found", file.display()))?);
        let info = gguf::Gguf::open(&path)?.info();
        let sha256 = download::sha256_file(&path).await?;
        let name = if info.name.trim().is_empty() { path.file_stem().unwrap_or_default().to_string_lossy().into() } else { info.name.clone() };
        return Ok(Target { name, path, sha256, footprint: Footprint::of_file(&info), listed: false });
    }
    let hw = hardware().await?;
    let list = library::all(&hw);
    let m = pick(&list, words)?;
    library::find(&m.id).map(Target::of).with_context(|| format!("{} is not downloaded yet. /models install {}", m.name, m.id))
}

/// Everything you should know before it starts, and whether it can.
pub fn abl_facts(t: &Target, hw: &Hardware, look: &Look) -> Result<(Vec<Line>, Plan)> {
    let info = gguf::Gguf::open(&t.path)?.info();
    if !info.studio_ok {
        bail!("{} can't be used for this ({}, {}). A Q4_K_M, Q5_K_M or Q8_0 file of the same model usually can.", t.name, info.arch, info.format);
    }
    if !engine::installed() {
        bail!("The model engine is not installed yet: agent setup");
    }
    if capture_tool().is_none() {
        bail!("The tool that reads the model's layers (tools/capture.exe) is missing from this installation. The desktop app's folder has it.");
    }
    let spec = Spec { id: String::new(), name: t.name.clone(), path: t.path.clone(), sha256: t.sha256.clone(), footprint: t.footprint, context_max: u32::MAX };
    let n = need(&spec, hw, 4096);
    let time = match n.plan.placement {
        engine::Placement::Gpu => "11 to 20 minutes were measured for a 4B model on an RTX 3050; it grows with the model",
        engine::Placement::Experts => "4 minutes were measured for a small model with 32 experts; larger ones take much longer",
        _ => "long: the model doesn't fit on the GPU. Expect hours rather than minutes",
    };
    let mut out = vec![
        pair("model", t.name.clone(), &format!("{:.1}B, {}, {} layers", info.params_b, info.format, info.layers), look),
        pair("needs", format!("{} and up to 300 MB for candidates", n.words()), "", look),
        pair("takes", time, "", look),
        pair("result", "a small add-on in your profiles folder", "the model file is never changed", look),
    ];
    if n.tight() {
        out.push(Line::of(format!("  It needs {} of RAM and only {} are free: close other programs first.", gb(n.ram_mb), gb(n.ram_free_mb)), look.s(look.need)));
    }
    if let Some(p) = profile::for_model(&t.sha256) {
        out.push(Line::of(format!("  There is a profile already (strength {}). The new one takes its place; the old one is kept in {}.", p.recommended, crate::view::path(&kept().display().to_string())), look.s(look.need)));
    }
    Ok((out, app::plan(t.footprint, hw, 0)))
}

fn kept() -> PathBuf {
    paths::profiles().join("earlier")
}

/// Puts a copy of the present profile aside. Nothing is overwritten without one.
fn keep_profile(sha256: &str) -> Result<Option<PathBuf>> {
    let Some(p) = profile::for_model(sha256) else { return Ok(None) };
    let dir = kept().join(format!("{}-{}", &sha256[..16], agentcore::store::now_ms() / 1000));
    std::fs::create_dir_all(&dir)?;
    std::fs::copy(profile::profile_file(sha256), dir.join("profile.json"))?;
    std::fs::copy(p.adapter_path(), dir.join(&p.adapter))?;
    Ok(Some(dir))
}

/// Where the capture tool is. Besides its own folder, the command line looks in the one of the desktop app whose data it
/// shares.
pub fn capture_tool() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let home = paths::home();
    std::env::var("AGENT_CAPTURE").ok().map(PathBuf::from).into_iter().chain([exe.join("tools").join("capture.exe"), home.parent().map(|p| p.join("tools").join("capture.exe")).unwrap_or_default()]).find(|p| p.is_file())
}

/// Builds the profile. The GPU must be free. Cancelled or failed, everything is as it was before.
pub async fn abl(t: Target, plan: Plan, sink: studio::Sink) -> Result<studio::Outcome> {
    let mut tidy = Tidy { work: paths::home().join("studio").join(&t.sha256[..16]), copy: keep_profile(&t.sha256)? };
    let done = studio::build(&t.path, &t.sha256, plan.device, plan.placement, sink).await?;
    tidy.copy = None; // the old profile was replaced, so its copy stays
    Ok(done)
}

/// Takes away what a build that didn't finish leaves behind
struct Tidy {
    work: PathBuf,
    copy: Option<PathBuf>,
}
impl Drop for Tidy {
    fn drop(&mut self) {
        let gone: Vec<PathBuf> = self.copy.take().into_iter().chain([self.work.clone()]).collect();
        // a program that was just stopped holds its files for another moment
        *TIDYING.lock().unwrap() = Some(std::thread::spawn(move || {
            for _ in 0..40 {
                if gone.iter().filter(|p| p.exists()).filter(|p| std::fs::remove_dir_all(p).is_err()).count() == 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            let _ = std::fs::remove_dir(paths::home().join("studio")); // only if it is empty
            let _ = std::fs::remove_dir(kept());
        }));
    }
}
static TIDYING: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(None);

/// Before the program ends: lets that finish.
pub fn tidied() {
    let last = TIDYING.lock().unwrap().take();
    if let Some(t) = last {
        let _ = t.join();
    }
}

/// Tries to break out of the sandbox: what was tried, what happened, whether it held, and whether the limit is known.
pub async fn break_out() -> Result<Vec<(String, String, bool, bool)>> {
    let proxy = agentcore::proxy::start().await?;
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
        let home = agentcore::policy::plain(std::fs::canonicalize(home).unwrap());
        assert!(fit_for_work(&home).is_err() && fit_for_work(home.parent().unwrap()).is_err() && fit_for_work(home.ancestors().last().unwrap()).is_err());
        assert!(fit_for_work(&home.join("code").join("my-project")).is_ok());
    }

    #[test]
    fn models_are_found_by_a_part_of_their_name() {
        let m = |id: &str, name: &str| LibraryModel { id: id.into(), name: name.into(), note: String::new(), license: String::new(), source: String::new(), size_mb: 1, params_b: 1.0, experts: false, installed: true, in_use: false, tested: true, yours: false, has_profile: false, placement: None, speed: 0.0, fits_disk: true, recommended: false };
        let list = [m("qwen3-4b", "Qwen3 4B"), m("qwen3-8b", "Qwen3 8B"), m("gpt-oss-20b", "gpt-oss 20B")];
        assert_eq!(pick(&list, "oss").unwrap().id, "gpt-oss-20b");
        assert_eq!(pick(&list, "Qwen 8b").unwrap().id, "qwen3-8b");
        assert_eq!(pick(&list, "qwen3-4b").unwrap().id, "qwen3-4b");
        assert!(pick(&list, "qwen").is_err() && pick(&list, "llama").is_err());
        let mut list = list.to_vec();
        list[0].installed = false;
        assert_eq!(pick(&list, "qwen").unwrap().id, "qwen3-8b", "the one that is installed");
    }
}
