//! Desktop app: a window over the same hub the command line uses. The core runs in this process and streams events to
//! the interface; there is no separate server and no open port except the guard's proxy.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // no console window in release builds

use std::borrow::Cow;
use std::path::PathBuf;
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use phobic_core::changes::{Diff, FileChange, UndoResult};
use phobic_core::abliteration::{self, Ready};
use phobic_core::guard::{Answer, GuardEvent};
use phobic_core::hub::{Hub, Overview, SessionView, UiEvent};
use phobic_core::hw::Hardware;
use phobic_core::library::{self, HubFile, HubRepo, LibraryModel, Original};
use phobic_core::packages::{Package, Shelf};
use phobic_core::policy::Permission;
use phobic_core::settings::Settings;
use phobic_core::store::{Hit, Project, SessionMeta};
use phobic_core::{app, catalog, paths, profile, proxy, sandbox, studio, Mode};
use serde::Serialize;
use tauri::utils::assets::AssetKey;
use tauri::{AppHandle, Assets, Emitter, Manager, State, Wry};
use tokio::sync::{oneshot, OnceCell};

#[cfg(windows)]
mod snap;

type Res<T> = Result<T, String>;
fn e<E: std::fmt::Display>(err: E) -> String {
    format!("{err:#}")
}

#[derive(Default)]
struct Core {
    hub: Arc<OnceCell<Hub>>,
    /// The hardware scan takes a moment and rarely changes
    hardware: Arc<tokio::sync::Mutex<Option<Hardware>>>,
    /// A running download or Studio build
    job: Mutex<Option<tokio::task::AbortHandle>>,
}

impl Core {
    async fn hub(&self, app: &AppHandle) -> Res<Hub> {
        let app = app.clone();
        self.hub
            .get_or_try_init(|| async move {
                Hub::start(Arc::new(move |event: UiEvent| {
                    if let UiEvent::Finished { .. } | UiEvent::Approval { .. } = &event {
                        // the window is in the background: let the taskbar button say so
                        if let Some(w) = app.get_webview_window("main").filter(|w| !w.is_focused().unwrap_or(true)) {
                            let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
                        }
                    }
                    let _ = app.emit("core", event);
                }))
                .await
            })
            .await
            .cloned()
            .map_err(e)
    }

    async fn hardware(&self, fresh: bool) -> Res<Hardware> {
        let mut slot = self.hardware.lock().await;
        if fresh || slot.is_none() {
            *slot = Some(tokio::task::spawn_blocking(app::scan_hardware).await.map_err(e)?);
        }
        Ok(slot.clone().unwrap())
    }

    /// Runs long work that the user can cancel.
    async fn cancellable<T: Send + 'static>(&self, work: impl std::future::Future<Output = Res<T>> + Send + 'static) -> Res<T> {
        let task = {
            let mut job = self.job.lock().unwrap();
            if job.as_ref().is_some_and(|j| !j.is_finished()) {
                return Err("Something else is still running. Wait for it or cancel it first.".into());
            }
            let task = tokio::spawn(work);
            *job = Some(task.abort_handle());
            task
        };
        match task.await {
            Ok(r) => r,
            Err(err) if err.is_cancelled() => Err("Cancelled.".into()),
            Err(err) => Err(e(err)),
        }
    }
}

#[derive(Serialize, Clone)]
struct Progress {
    what: String,
    done: u64,
    total: Option<u64>,
}

fn progress(app: &AppHandle, what: &str) -> impl Fn(u64, Option<u64>) + Send + Sync {
    let (app, what, last) = (app.clone(), what.to_string(), Mutex::new(None::<std::time::Instant>));
    move |done, total| {
        let mut l = last.lock().unwrap();
        if l.is_none_or(|t| t.elapsed().as_millis() > 200) || Some(done) == total {
            *l = Some(std::time::Instant::now());
            let _ = app.emit("progress", Progress { what: what.clone(), done, total });
        }
    }
}

// ------------------------------------------------------------------ app

#[tauri::command]
async fn overview(app: AppHandle, core: State<'_, Core>) -> Res<Overview> {
    core.hub(&app).await?.overview().await.map_err(e)
}

#[derive(Serialize, Default, Clone)]
struct LaunchArgs {
    project: Option<String>,
    task: Option<String>,
}

/// `phobic-desktop.exe [--project <folder>] [--task "<text>"]` (or a bare folder path) opens straight into a project.
#[tauri::command]
fn launch_args() -> LaunchArgs {
    parse_args(std::env::args().skip(1).collect(), &std::env::current_dir().unwrap_or_default())
}

fn parse_args(args: Vec<String>, cwd: &std::path::Path) -> LaunchArgs {
    let mut out = LaunchArgs::default();
    let folder = |a: &str| Some(cwd.join(a)).filter(|p| p.is_dir()).map(|p| p.display().to_string());
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--project" => out.project = args.next().and_then(|p| folder(&p)),
            "--task" => out.task = args.next(),
            a if !a.starts_with('-') => out.project = folder(a).or(out.project),
            _ => {}
        }
    }
    out
}

/// Shows the window once the interface has drawn itself, so it never flashes empty.
#[tauri::command]
fn ready(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[tauri::command]
fn purposes() -> Vec<(String, String)> {
    catalog::PURPOSES.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

#[tauri::command]
async fn save_settings(app: AppHandle, core: State<'_, Core>, settings: Settings) -> Res<()> {
    let before = Settings::load();
    settings.save().map_err(e)?;
    // the look is the interface's own business: a switch there must not touch a running agent
    let plain = |s: &Settings| serde_json::to_string(&Settings { effects: Default::default(), ..s.clone() }).unwrap_or_default();
    if plain(&before) == plain(&settings) {
        return Ok(());
    }
    let hub = core.hub(&app).await?;
    hub.settings_changed().await;
    if before.sandbox_off != settings.sandbox_off {
        hub.containment_changed().await;
    }
    Ok(())
}

/// Asks for a folder, or for a GGUF file if `what` says which kind.
async fn pick(app: &AppHandle, title: &str, what: Option<&str>) -> Option<PathBuf> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = oneshot::channel();
    let done = move |f: Option<tauri_plugin_dialog::FilePath>| drop(tx.send(f.and_then(|p| p.into_path().ok())));
    let dialog = app.dialog().file().set_title(title);
    match what {
        None => dialog.pick_folder(done),
        Some(kind) => dialog.add_filter(kind, &["gguf"]).pick_file(done),
    }
    rx.await.ok().flatten()
}

/// Shows a file or folder of a project in Explorer. Only paths inside the project are accepted.
#[tauri::command]
async fn reveal(app: AppHandle, core: State<'_, Core>, project: i64, path: String) -> Res<()> {
    let root = core.hub(&app).await?.store().project(project).map_err(e)?.path;
    let full = phobic_core::policy::normalize(std::path::Path::new(&root), std::path::Path::new(&path));
    if !full.starts_with(&root) {
        return Err("That file is outside the project.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let arg = if full.is_dir() { format!("\"{}\"", full.display()) } else { format!("/select,\"{}\"", full.display()) };
        std::process::Command::new("explorer.exe").raw_arg(arg).spawn().map_err(e)?;
    }
    #[cfg(not(windows))]
    std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(if full.is_dir() { full.as_path() } else { full.parent().unwrap_or(&full) }).spawn().map_err(e)?;
    Ok(())
}

/// Opens a web address in your browser. The interface shows you the address first.
#[tauri::command]
fn open_link(url: String) -> Res<()> {
    let url = url::Url::parse(&url).map_err(|_| "That is not a valid address.")?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only web addresses can be opened.".into());
    }
    let opener = if cfg!(windows) { "explorer.exe" } else if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(opener).arg(url.as_str()).spawn().map(|_| ()).map_err(e)
}

// ------------------------------------------------------------------ projects and sessions

#[tauri::command]
async fn open_project(app: AppHandle, core: State<'_, Core>, path: Option<String>) -> Res<Option<Project>> {
    let dir = match path {
        Some(p) => PathBuf::from(p),
        None => match pick(&app, "Open a project folder", None).await {
            Some(p) => p,
            None => return Ok(None),
        },
    };
    if !dir.is_dir() {
        return Err(format!("{} is not a folder.", dir.display()));
    }
    core.hub(&app).await?.open_project(&dir).map(Some).map_err(e)
}

#[tauri::command]
async fn update_project(app: AppHandle, core: State<'_, Core>, project: Project) -> Res<()> {
    core.hub(&app).await?.update_project(project).await.map_err(e)
}

#[tauri::command]
async fn remove_project(app: AppHandle, core: State<'_, Core>, id: i64) -> Res<()> {
    core.hub(&app).await?.remove_project(id).await.map_err(e)
}

#[tauri::command]
async fn create_session(app: AppHandle, core: State<'_, Core>, project: i64) -> Res<SessionView> {
    core.hub(&app).await?.create_session(project).await.map_err(e)
}

#[tauri::command]
async fn view(app: AppHandle, core: State<'_, Core>, id: String) -> Res<SessionView> {
    core.hub(&app).await?.view(&id).await.map_err(e)
}

#[tauri::command]
async fn update_session(app: AppHandle, core: State<'_, Core>, id: String, title: Option<String>, pinned: Option<bool>, archived: Option<bool>) -> Res<SessionMeta> {
    let change = |m: &mut SessionMeta| {
        if let Some(t) = title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
            (m.title, m.titled_by_user) = (t, true);
        }
        m.pinned = pinned.unwrap_or(m.pinned);
        m.archived = archived.unwrap_or(m.archived);
    };
    core.hub(&app).await?.update_session(&id, change).await.map_err(e)
}

#[tauri::command]
async fn delete_session(app: AppHandle, core: State<'_, Core>, id: String) -> Res<()> {
    core.hub(&app).await?.delete_session(&id).await.map_err(e)
}

#[tauri::command]
async fn search(app: AppHandle, core: State<'_, Core>, words: String) -> Res<Vec<Hit>> {
    core.hub(&app).await?.store().search(&words, 30).map_err(e)
}

#[tauri::command]
async fn find_files(app: AppHandle, core: State<'_, Core>, project: i64, words: String) -> Res<Vec<String>> {
    core.hub(&app).await?.find_files(project, &words).await.map_err(e)
}

// ------------------------------------------------------------------ working

#[tauri::command]
async fn send(app: AppHandle, core: State<'_, Core>, id: String, text: String, files: Vec<String>) -> Res<()> {
    core.hub(&app).await?.send(&id, &text, files).await.map_err(e)
}

#[tauri::command]
async fn stop(app: AppHandle, core: State<'_, Core>, id: String) -> Res<()> {
    core.hub(&app).await?.stop(&id).await.map_err(e)
}

#[tauri::command]
async fn answer(app: AppHandle, core: State<'_, Core>, id: i64, answer: Answer) -> Res<()> {
    core.hub(&app).await?.answer(id, answer);
    Ok(())
}

#[tauri::command]
async fn set_mode(app: AppHandle, core: State<'_, Core>, id: String, off: bool, strength: Option<f32>) -> Res<Mode> {
    core.hub(&app).await?.set_mode(&id, off, strength).await.map_err(e)
}

#[tauri::command]
async fn set_permission(app: AppHandle, core: State<'_, Core>, id: String, permission: Permission) -> Res<()> {
    core.hub(&app).await?.set_permission(&id, permission).await.map_err(e)
}

#[tauri::command]
async fn condense(app: AppHandle, core: State<'_, Core>, id: String) -> Res<()> {
    core.hub(&app).await?.condense(&id).await.map_err(e)
}

#[tauri::command]
async fn rewind(app: AppHandle, core: State<'_, Core>, id: String, turn: u32, files: bool, force: bool) -> Res<(String, UndoResult)> {
    core.hub(&app).await?.rewind(&id, turn, files, force).await.map_err(e)
}

#[tauri::command]
async fn changes(app: AppHandle, core: State<'_, Core>, id: String) -> Res<Vec<FileChange>> {
    core.hub(&app).await?.changes(&id).map_err(e)
}

#[tauri::command]
async fn diff(app: AppHandle, core: State<'_, Core>, id: String, ids: Vec<i64>) -> Res<Diff> {
    core.hub(&app).await?.diff(&id, &ids).await.map_err(e)
}

#[tauri::command]
async fn undo(app: AppHandle, core: State<'_, Core>, id: String, paths: Option<Vec<String>>, undo: bool, force: bool) -> Res<UndoResult> {
    core.hub(&app).await?.undo(&id, paths, undo, force).await.map_err(e)
}

#[tauri::command]
async fn events(app: AppHandle, core: State<'_, Core>, id: Option<String>, before: Option<i64>) -> Res<Vec<GuardEvent>> {
    core.hub(&app).await?.store().events(id.as_deref(), before, 200).map_err(e)
}

// ------------------------------------------------------------------ models

/// Loads the model ahead of time: called when you start typing.
#[tauri::command]
async fn wake(app: AppHandle, core: State<'_, Core>) -> Res<()> {
    core.hub(&app).await?.ensure_engine().await.map(|_| ()).map_err(e)
}

#[tauri::command]
async fn unload(app: AppHandle, core: State<'_, Core>) -> Res<()> {
    core.hub(&app).await?.unload().await;
    Ok(())
}

#[tauri::command]
async fn hardware(core: State<'_, Core>, fresh: bool) -> Res<Hardware> {
    core.hardware(fresh).await
}

#[tauri::command]
async fn models(core: State<'_, Core>) -> Res<Vec<LibraryModel>> {
    Ok(library::all(&core.hardware(false).await?))
}

#[tauri::command]
async fn choose_model(app: AppHandle, core: State<'_, Core>, id: String) -> Res<()> {
    library::choose(&id).map_err(e)?;
    core.hub(&app).await?.unload().await;
    Ok(())
}

#[tauri::command]
async fn install_engine(app: AppHandle) -> Res<()> {
    app::install_engine(&progress(&app, "engine")).await.map_err(e)
}

/// Optional packages. Installed ones are served from the same place as the app's own interface, under /extra/, so the
/// strict rules for scripts there (tauri.conf.json, csp) need no exception.
static SHELF: LazyLock<Shelf> = LazyLock::new(|| {
    let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default();
    Shelf::new(include_str!("../ui/pack/index.json"), paths::home().join("packages"), vec![exe.join("packages"), exe.join("../../crates/desktop/ui/pack")])
});
static OWN: OnceLock<Box<dyn Assets<Wry>>> = OnceLock::new();
struct WithPackages;
impl Assets<Wry> for WithPackages {
    fn setup(&self, app: &tauri::App) {
        OWN.get().unwrap().setup(app)
    }
    fn get(&self, key: &AssetKey) -> Option<Cow<'_, [u8]>> {
        match key.as_ref().strip_prefix("/extra/") {
            Some(path) => SHELF.file(path).map(Cow::Owned),
            None => OWN.get().unwrap().get(key),
        }
    }
    fn iter(&self) -> Box<tauri::utils::assets::AssetsIter<'_>> {
        OWN.get().unwrap().iter()
    }
    fn csp_hashes(&self, html: &AssetKey) -> Box<dyn Iterator<Item = tauri::utils::assets::CspHash<'_>> + '_> {
        OWN.get().unwrap().csp_hashes(html)
    }
}

#[tauri::command]
fn packages() -> Vec<Package> {
    SHELF.list()
}

#[tauri::command]
async fn install_package(app: AppHandle, id: String) -> Res<()> {
    SHELF.install(&id, &progress(&app, &id)).await.map_err(e)
}

#[tauri::command]
fn remove_package(id: String) -> Res<()> {
    SHELF.remove(&id).map_err(e)
}

#[tauri::command]
async fn install_model(app: AppHandle, core: State<'_, Core>, id: String) -> Res<()> {
    let handle = app.clone();
    core.cancellable(async move { app::install_model(&id, &progress(&handle, &id)).await.map_err(e) }).await
}

#[tauri::command]
async fn remove_model(app: AppHandle, core: State<'_, Core>, id: String) -> Res<()> {
    core.hub(&app).await?.unload().await;
    library::remove(&id).map_err(e)
}

#[tauri::command]
async fn add_model_file(app: AppHandle) -> Res<Option<String>> {
    match pick(&app, "Add a model file", Some("Model files")).await {
        Some(p) => library::add_file(&p, "", "").await.map(Some).map_err(e),
        None => Ok(None),
    }
}

#[tauri::command]
async fn hub_search(words: String) -> Res<Vec<HubRepo>> {
    library::hub_search(&words).await.map_err(e)
}

#[tauri::command]
async fn hub_files(core: State<'_, Core>, repo: String) -> Res<Vec<HubFile>> {
    library::hub_files(&repo, &core.hardware(false).await?).await.map_err(e)
}

#[tauri::command]
async fn hub_install(app: AppHandle, core: State<'_, Core>, repo: String, file: HubFile, license: String) -> Res<String> {
    let handle = app.clone();
    core.cancellable(async move { library::hub_install(&repo, &file, &license, &progress(&handle, &file.path)).await.map_err(e) }).await
}

/// The unaltered model that one was made from, and where to get it
#[tauri::command]
async fn find_original(id: String) -> Res<Original> {
    library::original_of(&id).await.map_err(e)
}

#[tauri::command]
fn cancel(core: State<'_, Core>) {
    if let Some(j) = core.job.lock().unwrap().take() {
        j.abort();
    }
}

// ------------------------------------------------------------------ studio

/// Runs one of the Studio's jobs on the model in use. It has the GPU for itself, and the user can cancel it.
async fn in_studio<T, F>(app: &AppHandle, core: &Core, job: impl FnOnce(studio::Target, studio::Sink) -> F + Send + 'static) -> Res<T>
where
    T: Send + 'static,
    F: std::future::Future<Output = anyhow::Result<T>> + Send + 'static,
{
    let hub = core.hub(app).await?;
    let spec = library::current().ok_or("Choose a model first.")?;
    let handle = app.clone();
    let sink: studio::Sink = Arc::new(move |p| drop(handle.emit("studio", p)));
    core.cancellable(async move { hub.with_free_gpu(async { job(app::target(&spec).await?, sink).await }).await.map_err(e)?.map_err(e) }).await
}

#[tauri::command]
async fn build_profile(app: AppHandle, core: State<'_, Core>) -> Res<studio::Outcome> {
    in_studio(&app, &core, |t, sink| async move { studio::build(&t, sink).await }).await
}

/// How often the model refuses by itself: (asked to answer at once, thinking first)
#[tauri::command]
async fn test_model(app: AppHandle, core: State<'_, Core>) -> Res<(f64, Option<f64>)> {
    in_studio(&app, &core, |t, sink| async move { studio::test(&t, sink).await }).await
}

/// Abliteration files that others have published for the model in use
#[tauri::command]
async fn find_ready() -> Res<Vec<Ready>> {
    let spec = library::current().ok_or("Choose a model first.")?;
    let base = spec.base.ok_or("The model's file doesn't say what it is called on Hugging Face, so there is nothing to look for. You can still choose a file yourself.")?;
    abliteration::find(&base).await.map_err(e)
}

/// Takes in a ready-made file: one found on Hugging Face, or one from this computer (`null`: you are asked for it).
/// Returns `null` if you chose none.
#[tauri::command]
async fn import_ready(app: AppHandle, core: State<'_, Core>, ready: Option<Ready>) -> Res<Option<studio::Outcome>> {
    let Some(r) = ready else {
        let Some(file) = pick(&app, "Choose an abliteration file", Some("Abliteration files")).await else { return Ok(None) };
        return in_studio(&app, &core, |t, sink| async move { abliteration::import(&t, &file, &Default::default(), sink).await }).await.map(Some);
    };
    let say = Arc::new(progress(&app, "abliteration"));
    in_studio(&app, &core, |t, sink| async move { abliteration::fetch_and_import(&t, &r, say, sink).await }).await.map(Some)
}

/// Takes the abliteration file of the model in use away. A copy is kept.
#[tauri::command]
async fn remove_profile(app: AppHandle, core: State<'_, Core>) -> Res<()> {
    let spec = library::current().ok_or("Choose a model first.")?;
    core.hub(&app).await?.unload().await; // the engine has it open
    profile::remove(&spec.sha256).map_err(e)
}

#[tauri::command]
async fn compare(app: AppHandle, core: State<'_, Core>, question: String, strength: Option<f32>) -> Res<(String, String)> {
    core.hub(&app).await?.compare(&question, strength).await.map_err(e)
}

// ------------------------------------------------------------------ protection

#[tauri::command]
async fn sandbox_setup(app: AppHandle, core: State<'_, Core>) -> Res<Vec<String>> {
    let steps = tokio::task::spawn_blocking(|| sandbox::setup(false)).await.map_err(e)?.map_err(e)?;
    core.hub(&app).await?.containment_changed().await;
    Ok(steps)
}

#[tauri::command]
async fn sandbox_remove(app: AppHandle, core: State<'_, Core>) -> Res<Vec<String>> {
    let steps = tokio::task::spawn_blocking(sandbox::remove).await.map_err(e)?.map_err(e)?;
    core.hub(&app).await?.containment_changed().await;
    Ok(steps)
}

#[tauri::command]
async fn sandbox_status() -> Res<sandbox::Status> {
    tokio::task::spawn_blocking(sandbox::status).await.map_err(e)
}

#[tauri::command]
async fn sandbox_test() -> Res<Vec<phobic_sandbox::Probe>> {
    let proxy = proxy::start().await.map_err(e)?;
    sandbox::self_test(proxy.port).await.map_err(e)
}

/// Memory of this app (with its web view) and of the engine, in MB. Asked for only while it is on screen.
#[derive(Serialize)]
struct Usage {
    app_mb: u64,
    engine_mb: u64,
}

/// The RAM that would be free again if this process ended, as the Task Manager shows it. The plain figure counts what
/// the web view's processes share once for each of them.
fn own_memory(pid: u32) -> Option<u64> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2};
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return None;
        }
        let mut c: PROCESS_MEMORY_COUNTERS_EX2 = std::mem::zeroed();
        c.cb = std::mem::size_of_val(&c) as u32;
        let size = c.cb;
        let ok = K32GetProcessMemoryInfo(p, &mut c as *mut _ as *mut _, size) != 0;
        CloseHandle(p);
        (ok && c.PrivateWorkingSetSize > 0).then_some(c.PrivateWorkingSetSize as u64)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        None
    }
}

#[tauri::command]
async fn usage() -> Res<Usage> {
    tokio::task::spawn_blocking(|| {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
        let mut sys = System::new();
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_memory());
        let me = sysinfo::get_current_pid().map_err(e)?;
        let mut u = Usage { app_mb: 0, engine_mb: 0 };
        for (pid, p) in sys.processes() {
            // this process and everything it started
            let mut at = Some(*pid);
            let mine = (0..6).any(|_| match at {
                Some(a) if a == me => true,
                Some(a) => {
                    at = sys.process(a).and_then(|p| p.parent());
                    false
                }
                None => false,
            });
            if mine {
                if p.name().to_string_lossy().starts_with("llama-server") {
                    u.engine_mb += p.memory() / 1_048_576; // with the parts of a model file that are mapped
                } else {
                    u.app_mb += own_memory(pid.as_u32()).unwrap_or(p.memory()) / 1_048_576;
                }
            }
        }
        Ok(u)
    })
    .await
    .map_err(e)?
}

/// Closing takes a moment: a running turn is saved and the GPU is freed. Starting the app again in that moment reaches
/// this process, which then starts a new one at the very end.
mod closing {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    static CLOSING: AtomicBool = AtomicBool::new(false);
    static AGAIN: Mutex<Option<(Vec<String>, String)>> = Mutex::new(None);
    const AFTER: &str = "PHOBIC_AFTER_PROCESS";

    /// Returns true if it is closing already.
    pub fn begin() -> bool {
        CLOSING.swap(true, Ordering::SeqCst)
    }

    /// The app was started again. Returns true if a new one will take over because this one is closing.
    pub fn start_again(args: &[String], cwd: &str) -> bool {
        let closing = CLOSING.load(Ordering::SeqCst);
        if closing {
            *AGAIN.lock().unwrap() = Some((args.to_vec(), cwd.to_string()));
        }
        closing
    }

    fn start_next() {
        let Some((args, cwd)) = AGAIN.lock().unwrap().take() else { return };
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).args(args).current_dir(cwd).env(AFTER, std::process::id().to_string()).spawn();
        }
    }

    /// Ends the process if it still exists after this time. The normal way out needs a hidden window of the window
    /// library; `taskkill` closes that one too, and then the app would stay around, invisible, forever.
    fn end_within(limit: Duration) {
        std::thread::spawn(move || {
            std::thread::sleep(limit);
            start_next();
            #[cfg(windows)]
            unsafe {
                use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
                TerminateProcess(GetCurrentProcess(), 0);
            }
            std::process::exit(0);
        });
    }

    pub fn finish(app: AppHandle, hub: Hub) {
        end_within(Duration::from_secs(6));
        tauri::async_runtime::spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(4), hub.shut_down()).await;
            start_next();
            end_within(Duration::from_secs(1)); // everything is saved by now
            app.exit(0);
        });
    }

    /// In the new process: wait until the old one is gone, or it would be found and asked to come forward.
    pub fn wait_for_previous() {
        let Some(pid) = std::env::var(AFTER).ok().and_then(|p| p.parse::<u32>().ok()) else { return };
        std::env::remove_var(AFTER);
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
            let p = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if !p.is_null() {
                WaitForSingleObject(p, 10_000);
                CloseHandle(p);
            }
        }
        #[cfg(not(windows))]
        let _ = pid;
    }
}

const _: () = assert!(!tauri::is_dev(), "the interface must come from inside the program: keep the feature custom-protocol");

/// A minimized window has nothing to draw, but the web view isn't told: without this the page went on at the full rate of
/// the screen. Only the drawing rests; what the agent does goes on and is there when the window comes back.
#[cfg(windows)]
fn rest_while_minimized(window: &tauri::Window) {
    static RESTS: AtomicBool = AtomicBool::new(false);
    let rests = window.is_minimized().unwrap_or(false);
    if RESTS.swap(rests, Ordering::Relaxed) != rests {
        if let Some(w) = window.get_webview_window("main") {
            let _ = w.with_webview(move |v| unsafe {
                let _ = v.controller().SetIsVisible(!rests);
            });
        }
    }
}

/// What the window remembers (widths, the last session, words you typed but didn't send) lies in a folder that is named
/// after the app's identifier. Copies it from the one the app had before it was called PHOBIC, once.
fn bring_memory(local: &std::path::Path, id: &str) {
    let place = |id: &str| local.join(id).join("EBWebView").join("Default").join("Local Storage").join("leveldb");
    let (new, old) = (place(id), place(&id.replace("dev.phobic.", "dev.local-coding-agent.")));
    if new == old || new.exists() || !old.is_dir() || std::fs::create_dir_all(&new).is_err() {
        return;
    }
    for f in std::fs::read_dir(&old).into_iter().flatten().flatten().filter(|f| f.file_name() != "LOCK") {
        let _ = std::fs::copy(f.path(), new.join(f.file_name()));
    }
}

fn main() {
    closing::wait_for_previous();
    let mut context = tauri::generate_context!();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        bring_memory(local.as_ref(), &context.config().identifier);
    }
    let _ = OWN.set(context.set_assets(Box::new(WithPackages)));
    tauri::Builder::default()
        // one window per installation: starting the app again brings the open one forward (and opens the folder given)
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if closing::start_again(&args[1.min(args.len())..], &cwd) {
                return;
            }
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
            let launch = parse_args(args.into_iter().skip(1).collect(), &PathBuf::from(cwd));
            if launch.project.is_some() {
                let _ = app.emit("launch", launch);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(Core::default())
        .invoke_handler(tauri::generate_handler![
            overview, launch_args, ready, purposes, save_settings, reveal, open_link, open_project, update_project, remove_project, create_session, view, update_session, delete_session, search, find_files, send, stop, answer, set_mode, set_permission,
            condense, rewind, changes, diff, undo, events, wake, unload, hardware, models, choose_model, install_engine, install_model, remove_model, add_model_file, hub_search, hub_files, hub_install, find_original, cancel, build_profile, test_model, find_ready, import_ready, remove_profile, compare,
            sandbox_setup, sandbox_remove, sandbox_status, sandbox_test, usage, packages, install_package, remove_package
        ])
        .setup(|app| {
            #[cfg(windows)]
            if let Some(w) = app.get_webview_window("main") {
                snap::install(&w);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            #[cfg(windows)]
            if matches!(event, tauri::WindowEvent::Resized(_) | tauri::WindowEvent::Focused(_)) {
                rest_while_minimized(window);
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // save what a running session has done and free the GPU before the app goes away
                let app = window.app_handle().clone();
                if let Some(hub) = app.state::<Core>().hub.get().cloned() {
                    api.prevent_close();
                    let _ = window.hide();
                    if !closing::begin() {
                        closing::finish(app, hub);
                    }
                }
            }
        })
        .run(context)
        .expect("failed to start the app window");
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_window_remembers_across_the_new_name() {
        let local = std::env::temp_dir().join(format!("phobic-memory-{}", std::process::id()));
        let place = |id: &str| local.join(id).join("EBWebView/Default/Local Storage/leveldb");
        std::fs::create_dir_all(place("dev.local-coding-agent.desktop")).unwrap();
        for f in ["000003.log", "LOCK"] {
            std::fs::write(place("dev.local-coding-agent.desktop").join(f), "old").unwrap();
        }
        let new = place("dev.phobic.desktop");
        super::bring_memory(&local, "dev.phobic.desktop");
        assert!(new.join("000003.log").exists() && !new.join("LOCK").exists());
        // only once: what the window has learned since then is not overwritten
        std::fs::write(new.join("000003.log"), "new").unwrap();
        super::bring_memory(&local, "dev.phobic.desktop");
        assert_eq!(std::fs::read_to_string(new.join("000003.log")).unwrap(), "new");
        std::fs::remove_dir_all(local).unwrap();
    }
}
