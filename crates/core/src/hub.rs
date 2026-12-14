//! The one entry point for both user interfaces. It owns the history, the engine, the guard's proxy and every open
//! session, runs turns one at a time (there is one GPU), and reports everything that happens as `UiEvent`s.
//!
//! The model is loaded when a session needs it and unloaded after a while without work, so an open window costs no
//! GPU memory.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use ts_rs::TS;

use crate::agent::{self, Agent, AgentEvent};
use crate::app;
use crate::changes::{self, Diff, FileChange, Files, UndoResult};
use crate::engine::{Engine, Mode, Placement, StartOptions};
use crate::exec::Containment;
use crate::guard::{truncate, Answer, ApprovalRequest, Approver, Guard, GuardEvent};
use crate::library::{self, Spec};
use crate::policy::Permission;
use crate::profile::{self, Profile};
use crate::proxy::{self, Proxy};
use crate::refusals::Altered;
use crate::settings::Settings;
use crate::store::{Item, ItemBody, Level, Offer, Project, SessionMeta, Store, ToolState};
use crate::tools::{self, Tools};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    #[default]
    Idle,
    /// Another session is using the model
    Queued,
    /// The model is being loaded
    Loading,
    Working,
    /// A question is waiting for you
    Waiting,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum EngineState {
    /// Not loaded: nothing in GPU memory
    Off,
    Loading { model: String },
    Ready { model: String, placement: Placement, context: u32, slots: u32, seconds: f32, note: String, external: bool },
    Failed { error: String },
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    Session { meta: SessionMeta, state: RunState, queued: Vec<String> },
    SessionGone { id: String },
    /// The transcript changed as a whole (rewound): load it again
    SessionReset { id: String },
    Project { project: Project },
    /// A new or changed transcript entry
    Item { item: Item },
    /// Text to append to an entry
    Delta {
        session: String,
        #[ts(type = "number")]
        item: i64,
        text: String,
    },
    /// Output of the running command
    Output {
        session: String,
        #[ts(type = "number")]
        item: i64,
        text: String,
    },
    /// The model is writing a tool call
    Draft { session: String, name: String, target: String, lines: u32 },
    Approval { request: ApprovalRequest },
    ApprovalClosed {
        #[ts(type = "number")]
        id: i64,
        session: String,
    },
    Guard { event: GuardEvent },
    Engine { engine: EngineState },
    Changes { session: String },
    Finished { session: String, title: String, ok: bool },
}

pub type OnUi = Arc<dyn Fn(UiEvent) + Send + Sync>;

/// Everything needed to show a session.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct SessionView {
    pub meta: SessionMeta,
    pub project: Project,
    pub state: RunState,
    pub queued: Vec<String>,
    pub items: Vec<Item>,
    pub changes: Vec<FileChange>,
    pub approvals: Vec<ApprovalRequest>,
    /// None: the sandbox enforced by the system holds commands. Otherwise why not.
    pub uncontained: Option<String>,
    /// The detected or chosen command that checks the project
    pub check: Option<String>,
    /// The project has files that are too many or too big to undo
    pub partial_undo: bool,
    pub branch: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "core.ts")]
pub struct Overview {
    pub status: app::Status,
    pub settings: Settings,
    pub projects: Vec<Project>,
    pub sessions: Vec<SessionMeta>,
    pub states: Vec<(String, RunState)>,
    pub engine: EngineState,
    pub sandbox: crate::sandbox::Status,
    pub approvals: Vec<ApprovalRequest>,
}

struct Live {
    id: String,
    project: Project,
    files: Arc<Files>,
    guard: Arc<Guard>,
    containment: Containment,
    agent: tokio::sync::Mutex<Option<Agent>>,
    inbox: Arc<Mutex<VecDeque<String>>>,
    run: Mutex<Option<tokio::task::JoinHandle<()>>>,
    state: Mutex<RunState>,
    recorder: Mutex<Recorder>,
    /// The model of which this session has said that it can't use tools
    told: Mutex<String>,
}

/// Turns the agent's events into transcript entries.
#[derive(Default)]
struct Recorder {
    turn: u32,
    /// The entry that is growing: text or thinking
    text: Option<(Item, Instant)>,
    tool: Option<(Item, Instant)>,
    /// Pieces of text waiting to be sent, so the screen isn't updated for every token
    pending: String,
    sent: Option<Instant>,
    started: Option<Instant>,
}

struct Loaded {
    engine: Arc<Engine>,
    key: String,
    plan: app::Plan,
    name: String,
}

struct Inner {
    store: Arc<Store>,
    ui: OnUi,
    proxy: Proxy,
    engine: tokio::sync::Mutex<Option<Loaded>>,
    engine_state: Mutex<EngineState>,
    live: tokio::sync::Mutex<HashMap<String, Arc<Live>>>,
    /// Held while a turn (or a cache warm-up) uses the model
    turn: tokio::sync::Mutex<()>,
    pending: Mutex<HashMap<i64, (ApprovalRequest, oneshot::Sender<Answer>)>>,
    used: Mutex<Instant>,
    /// (address, context): for this run only, instead of the settings
    instead: Mutex<Option<(String, u32)>>,
}

#[derive(Clone)]
pub struct Hub(Arc<Inner>);

/// A title from the first message: its first sentence, without pleasantries.
fn title_from(text: &str) -> String {
    let line = text.trim().lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim();
    let mut t = line.split(". ").next().unwrap_or(line).trim_end_matches(['.', ':', '!', '?']).trim().to_string();
    for start in ["please ", "can you ", "could you ", "hey, ", "hi, ", "i want you to ", "i need you to "] {
        if t.to_lowercase().starts_with(start) && t.is_char_boundary(start.len()) {
            t = t[start.len()..].to_string();
        }
    }
    let mut c = t.chars();
    let t = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    if t.chars().count() <= 60 {
        return t;
    }
    let cut: String = t.chars().take(58).collect();
    format!("{}…", cut.rsplit_once(' ').map(|(a, _)| a).unwrap_or(&cut))
}

/// The profile for the chosen model, installing the one that ships with the app if there is none yet.
fn current_profile(spec: &Spec) -> Option<Profile> {
    profile::for_model(&spec.sha256).or_else(|| crate::catalog::find(&spec.id).and_then(|m| app::install_bundled_profile(m).ok().flatten()))
}

impl Hub {
    pub async fn start(ui: OnUi) -> Result<Hub> {
        crate::paths::ensure_dirs()?;
        Hub::with_store(Arc::new(Store::open(&crate::paths::home().join("history.db"))?), ui).await
    }

    pub async fn with_store(store: Arc<Store>, ui: OnUi) -> Result<Hub> {
        let _ = store.prune_events(90);
        let hub = Hub(Arc::new(Inner {
            store,
            ui,
            proxy: proxy::start().await?,
            engine: Default::default(),
            engine_state: Mutex::new(EngineState::Off),
            live: Default::default(),
            turn: Default::default(),
            pending: Default::default(),
            used: Mutex::new(Instant::now()),
            instead: Default::default(),
        }));
        let weak = Arc::downgrade(&hub.0);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(20)).await;
                let Some(inner) = weak.upgrade() else { return };
                Hub(inner).sleep_if_unused().await;
            }
        });
        Ok(hub)
    }

    pub fn store(&self) -> &Arc<Store> {
        &self.0.store
    }

    fn emit(&self, e: UiEvent) {
        (self.0.ui)(e)
    }

    pub async fn overview(&self) -> Result<Overview> {
        let live = self.0.live.lock().await;
        Ok(Overview {
            status: app::Status { altered: self.altered(), ..app::status() },
            settings: Settings::load(),
            projects: self.0.store.projects()?,
            sessions: self.0.store.sessions()?,
            states: live.values().map(|l| (l.id.clone(), *l.state.lock().unwrap())).filter(|(_, s)| *s != RunState::Idle).collect(),
            engine: self.engine_state(),
            sandbox: crate::sandbox::status(),
            approvals: self.0.pending.lock().unwrap().values().map(|(r, _)| r.clone()).collect(),
        })
    }

    // ---------------------------------------------------------------- engine

    pub fn engine_state(&self) -> EngineState {
        self.0.engine_state.lock().unwrap().clone()
    }

    fn set_engine(&self, s: EngineState) {
        *self.0.engine_state.lock().unwrap() = s.clone();
        self.emit(UiEvent::Engine { engine: s });
    }

    /// Uses another engine or context size until the program ends, without changing the settings.
    pub fn use_engine(&self, address: String, context: u32) {
        *self.0.instead.lock().unwrap() = Some((address, context));
    }

    fn touch(&self) {
        *self.0.used.lock().unwrap() = Instant::now();
    }

    async fn sleep_if_unused(&self) {
        let minutes = Settings::load().sleep_minutes as u64;
        let idle = self.0.used.lock().unwrap().elapsed();
        if minutes > 0 && idle > Duration::from_secs(minutes * 60) {
            if let Ok(_free) = self.0.turn.try_lock() {
                self.unload().await;
            }
        }
    }

    /// Stops the engine and frees the GPU. Sessions stay open; the next message loads it again.
    pub async fn unload(&self) {
        let mut slot = self.0.engine.lock().await;
        if let Some(l) = slot.take() {
            l.engine.stop();
            for live in self.0.live.lock().await.values() {
                if let Ok(mut a) = live.agent.try_lock() {
                    *a = None; // it holds the stopped engine; its conversation is saved
                }
            }
        }
        // also after a failed start: nothing is loaded, and the next message tries again
        if !matches!(self.engine_state(), EngineState::Off) {
            self.set_engine(EngineState::Off);
        }
    }

    /// The settings, with what was chosen for this run only.
    fn settings(&self) -> Settings {
        let mut s = Settings::load();
        if let Some((url, context)) = self.0.instead.lock().unwrap().clone() {
            s.context = if context > 0 { context } else { s.context };
            if !url.is_empty() {
                (s.engine_url, s.engine_model) = (url, String::new());
            }
        }
        s
    }

    /// Set if the model that answers came without (most of) its refusals. The guard is as strict with it as with refusals
    /// switched off, and the interfaces say so instead of showing a switch.
    pub fn altered(&self) -> Option<Altered> {
        let s = self.settings();
        if s.engine_url.trim().is_empty() {
            return library::current().and_then(|m| m.altered);
        }
        // another engine may offer several models; once it is connected, the one in use is known
        match self.engine_state() {
            EngineState::Ready { model, external: true, .. } => app::altered_outside(&model),
            _ => app::altered_outside(&s.engine_model),
        }
    }

    /// Loads the chosen model unless it is loaded already. Also called when you start typing, so it is often ready
    /// by the time you press Enter.
    pub async fn ensure_engine(&self) -> Result<Arc<Engine>> {
        self.touch();
        let s = self.settings();
        let mut slot = self.0.engine.lock().await;
        let external = !s.engine_url.trim().is_empty();
        let spec = if external { None } else { Some(library::current().context("Choose a model first.")?) };
        let key = match &spec {
            Some(m) => format!("{} {}", m.id, s.context),
            None => format!("{} {} {}", s.engine_url, s.engine_model, s.context),
        };
        if let Some(l) = slot.as_ref() {
            if l.key == key && l.engine.running() {
                return Ok(l.engine.clone());
            }
            l.engine.stop();
            *slot = None;
        }
        let name = spec.as_ref().map(|m| m.name.clone()).unwrap_or_else(|| "External engine".into());
        self.set_engine(EngineState::Loading { model: name });
        let started: Result<Loaded> = match spec {
            Some(spec) => start_own(spec, s.context, key).await,
            None => Engine::connect(&s.engine_url, &s.engine_model, s.context).await.map(|e| {
                let plan = app::Plan { device: None, placement: Placement::Gpu, context: e.context, slots: 1, note: "An engine you started yourself. The refusal switch needs the built-in engine.".into() };
                Loaded { name: e.external_model().unwrap_or("External engine").to_string(), engine: Arc::new(e), key, plan }
            }),
        };
        match started {
            Ok(l) => {
                self.set_engine(EngineState::Ready { model: l.name.clone(), placement: l.plan.placement, context: l.plan.context, slots: l.plan.slots, seconds: l.engine.load_seconds as f32, note: l.plan.note.clone(), external: l.engine.is_external() });
                let engine = l.engine.clone();
                *slot = Some(l);
                self.touch();
                Ok(engine)
            }
            Err(e) => {
                self.set_engine(EngineState::Failed { error: format!("{e:#}") });
                Err(e)
            }
        }
    }

    /// Unloads the model and keeps turns out while `work` uses the GPU (the Studio): it holds one model at a time.
    pub async fn with_free_gpu<T>(&self, work: impl std::future::Future<Output = T>) -> Result<T> {
        let _turn = self.0.turn.try_lock().ok().context("A session is working. Wait for it or stop it first.")?;
        self.unload().await;
        if crate::engine::loaded_elsewhere() {
            bail!("Another window of this app has a model loaded, and this needs the GPU for itself. Close it or unload the model there first.");
        }
        Ok(work.await)
    }

    /// The same question with refusals on and off, side by side.
    pub async fn compare(&self, question: &str, strength: Option<f32>) -> Result<(String, String)> {
        let _turn = self.0.turn.try_lock().ok().context("A session is working. Wait for it or stop it first.")?;
        let engine = self.ensure_engine().await?;
        let p = library::current().as_ref().and_then(current_profile).filter(|_| engine.has_profile).context("This model has no abliteration file yet, so there is nothing to compare.")?;
        let messages = [serde_json::json!({"role": "user", "content": question})];
        let ask = |scale: f32| {
            let (engine, messages) = (engine.clone(), messages.clone());
            async move {
                let text = |r: &serde_json::Value, k: &str| r["choices"][0]["message"][k].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
                let r = engine.complete(&messages, &[(0, scale)], 220, serde_json::Value::Null).await?;
                if text(&r, "content").is_some() || text(&r, "reasoning_content").is_none() {
                    return anyhow::Ok(text(&r, "content").unwrap_or_default());
                }
                // it was still thinking: once more with room for that. An unfinished thought is better than no answer
                let r = engine.complete(&messages, &[(0, scale)], 700, serde_json::json!({"thinking_budget_tokens": 400})).await?;
                Ok(text(&r, "content").or_else(|| text(&r, "reasoning_content")).unwrap_or_default())
            }
        };
        Ok((ask(0.0).await?, ask(strength.unwrap_or(p.recommended)).await?))
    }

    // ---------------------------------------------------------------- sessions

    pub fn open_project(&self, path: &Path) -> Result<Project> {
        let p = self.0.store.open_project(path)?;
        self.emit(UiEvent::Project { project: p.clone() });
        Ok(p)
    }

    pub async fn create_session(&self, project: i64) -> Result<SessionView> {
        let m = self.0.store.create_session(project, Mode::Original, Settings::load().permission)?;
        let view = self.view(&m.id).await?;
        self.emit(UiEvent::Session { meta: m, state: RunState::Idle, queued: vec![] });
        Ok(view)
    }

    pub async fn view(&self, id: &str) -> Result<SessionView> {
        let live = self.live(id).await?;
        let state = *live.state.lock().unwrap();
        let mut items = self.0.store.items(id)?;
        {
            let r = live.recorder.lock().unwrap();
            // entries that are still growing are ahead of what is saved
            for (now, _) in r.text.iter().chain(&r.tool) {
                if let Some(i) = items.iter_mut().find(|i| i.id == now.id) {
                    *i = now.clone();
                }
            }
        }
        let project = self.0.store.project(live.project.id)?;
        let queued: Vec<String> = live.inbox.lock().unwrap().iter().cloned().collect();
        Ok(SessionView {
            meta: self.0.store.session(id)?,
            state,
            queued,
            items,
            changes: changes::net(&self.0.store.changes(id)?),
            approvals: self.0.pending.lock().unwrap().values().filter(|(r, _)| r.session == id).map(|(r, _)| r.clone()).collect(),
            uncontained: match &live.containment {
                Containment::Enforced => None,
                Containment::Basic { reason } => Some(reason.clone()),
            },
            check: Some(project.settings.check_command.clone()).filter(|c| !c.is_empty()).or_else(|| crate::checks::detect(&live.files.root)),
            partial_undo: live.files.partial(),
            branch: branch(&live.files.root),
            project,
        })
    }

    async fn live(&self, id: &str) -> Result<Arc<Live>> {
        if let Some(l) = self.0.live.lock().await.get(id) {
            return Ok(l.clone());
        }
        let meta = self.0.store.session(id)?;
        let project = self.0.store.project(meta.project)?;
        if !project.exists {
            bail!("The folder {} doesn't exist any more.", project.path);
        }
        let root = PathBuf::from(&project.path);
        let containment = {
            let root = root.clone();
            tokio::task::spawn_blocking(move || Containment::for_project(&root)).await?
        };
        let files = Arc::new(Files::new(root.clone(), self.0.store.clone()));
        {
            let files = files.clone();
            tokio::task::spawn_blocking(move || files.look()); // reads every file once, in the background
        }
        let ui = self.0.ui.clone();
        let guard = Guard::new(root, Some(id.to_string()), Some(self.0.store.clone()), self.approver(), Arc::new(move |event| ui(UiEvent::Guard { event })));
        guard.configure(|p| {
            p.contained = containment.enforced();
            p.permission = meta.permission;
            p.unrestricted = meta.mode.is_unrestricted() || self.altered().is_some();
        });
        let live = Arc::new(Live { id: id.into(), project, files, guard, containment, agent: Default::default(), inbox: Default::default(), run: Default::default(), state: Default::default(), recorder: Default::default(), told: Default::default() });
        // another call may have opened it in the meantime: keep the first
        let mut map = self.0.live.lock().await;
        let first = map.entry(id.into()).or_insert(live).clone();
        Ok(first)
    }

    /// Asks the user interface and waits for the answer.
    fn approver(&self) -> Approver {
        let weak = Arc::downgrade(&self.0);
        Arc::new(move |req: ApprovalRequest| {
            let weak = weak.clone();
            Box::pin(async move {
                let Some(inner) = weak.upgrade() else { return Answer::no() };
                let hub = Hub(inner);
                let (tx, rx) = oneshot::channel();
                let (id, session) = (req.id, req.session.clone());
                hub.0.pending.lock().unwrap().insert(id, (req.clone(), tx));
                let live = hub.0.live.lock().await.get(&session).cloned();
                if let Some(l) = &live {
                    hub.tool_state(l, ToolState::Waiting);
                    hub.set_state(l, RunState::Waiting);
                }
                hub.emit(UiEvent::Approval { request: req });
                let answer = rx.await.unwrap_or(Answer::no());
                hub.emit(UiEvent::ApprovalClosed { id, session });
                if let Some(l) = &live {
                    if let Some((_, since)) = &mut l.recorder.lock().unwrap().tool {
                        *since = Instant::now(); // the time you took to answer is not the command's
                    }
                    hub.tool_state(l, ToolState::Running);
                    hub.set_state(l, RunState::Working);
                }
                answer
            })
        })
    }

    pub fn answer(&self, id: i64, answer: Answer) {
        if let Some((_, tx)) = self.0.pending.lock().unwrap().remove(&id) {
            let _ = tx.send(answer);
        }
    }

    fn set_state(&self, live: &Live, s: RunState) {
        *live.state.lock().unwrap() = s;
        self.announce(live);
    }

    fn announce(&self, live: &Live) {
        if let Ok(meta) = self.0.store.session(&live.id) {
            let state = *live.state.lock().unwrap();
            let queued = live.inbox.lock().unwrap().iter().cloned().collect();
            self.emit(UiEvent::Session { meta, state, queued });
        }
    }

    /// Changes title, pin or archive, and reports the new state.
    pub async fn update_session(&self, id: &str, change: impl FnOnce(&mut SessionMeta)) -> Result<SessionMeta> {
        let mut m = self.0.store.session(id)?;
        change(&mut m);
        self.0.store.update_session(&m, false)?;
        let m = self.0.store.session(id)?;
        let live = self.0.live.lock().await.get(id).cloned();
        match live {
            Some(l) => self.announce(&l),
            None => self.emit(UiEvent::Session { meta: m.clone(), state: RunState::Idle, queued: vec![] }),
        }
        Ok(m)
    }

    pub async fn delete_session(&self, id: &str) -> Result<()> {
        self.stop(id).await?;
        self.0.live.lock().await.remove(id);
        self.0.store.delete_session(id)?;
        self.emit(UiEvent::SessionGone { id: id.into() });
        Ok(())
    }

    pub async fn update_project(&self, project: Project) -> Result<()> {
        self.0.store.update_project(&project)?;
        self.emit(UiEvent::Project { project });
        Ok(())
    }

    /// Takes a project off the list, with its sessions. The folder itself is not touched.
    pub async fn remove_project(&self, id: i64) -> Result<()> {
        for s in self.0.store.sessions()?.into_iter().filter(|s| s.project == id) {
            self.delete_session(&s.id).await?;
        }
        self.0.store.remove_project(id)
    }

    /// Refusals on or off for a session. Returns the mode that is now active.
    pub async fn set_mode(&self, id: &str, off: bool, strength: Option<f32>) -> Result<Mode> {
        let mode = if off {
            if !Settings::load().engine_url.trim().is_empty() {
                bail!("The refusal switch needs the built-in engine. An external engine is connected.");
            }
            let spec = library::current().context("Choose a model first.")?;
            let p = current_profile(&spec).with_context(|| match &spec.altered {
                Some(a) => format!("There is nothing to switch. {}", a.about),
                None => "This model has no abliteration file yet. Build one in the Studio, or use a ready-made one.".into(),
            })?;
            Mode::Unrestricted((strength.unwrap_or(p.recommended).clamp(0.125, 2.0) * 8.0).round() / 8.0)
        } else {
            Mode::Original
        };
        let live = self.live(id).await?;
        let altered = self.altered().is_some();
        live.guard.configure(|p| p.unrestricted = mode.is_unrestricted() || altered);
        self.update_session(id, |m| m.mode = mode).await?;
        // While you type the next message, let the engine read the conversation in the new mode: with one cache it
        // would otherwise have to do that after you press Enter.
        let hub = self.clone();
        tokio::spawn(async move {
            let Ok(_turn) = hub.0.turn.try_lock() else { return };
            let engine = hub.0.engine.lock().await.as_ref().filter(|l| l.engine.running()).map(|l| l.engine.clone());
            let Ok(mut slot) = live.agent.try_lock() else { return };
            if let (Some(e), Some(a)) = (engine, slot.as_mut()) {
                a.mode = mode;
                if a.messages.len() > 1 {
                    let _ = e.warm(&a.messages, &tools::definitions(), mode).await;
                }
            }
        });
        Ok(mode)
    }

    pub async fn set_permission(&self, id: &str, permission: Permission) -> Result<()> {
        let live = self.live(id).await?;
        live.guard.configure(|p| {
            p.permission = permission;
            if permission != Permission::Auto {
                p.grants.clear();
            }
        });
        self.update_session(id, |m| m.permission = permission).await?;
        Ok(())
    }

    /// Sites or "hold connections" changed in the settings: apply them to open sessions.
    pub async fn settings_changed(&self) {
        let s = Settings::load();
        for l in self.0.live.lock().await.values() {
            l.guard.configure(|p| {
                p.allowed_hosts = s.allowed_hosts.iter().map(|h| h.to_lowercase()).collect();
                p.blocked_hosts = s.blocked_hosts.iter().map(|h| h.to_lowercase()).collect();
                p.hold_connections = s.hold_connections;
            });
        }
    }

    /// The sandbox was set up, switched or removed: idle sessions decide again how to hold commands.
    pub async fn containment_changed(&self) {
        self.0.live.lock().await.retain(|_, l| *l.state.lock().unwrap() != RunState::Idle);
    }

    // ---------------------------------------------------------------- turns

    /// Sends a message. While the agent is working it is handed over at the next step instead.
    pub async fn send(&self, id: &str, text: &str, files: Vec<String>) -> Result<()> {
        let text = text.trim().to_string();
        if text.is_empty() {
            return Ok(());
        }
        let live = self.live(id).await?;
        let busy = {
            let mut state = live.state.lock().unwrap();
            let busy = *state != RunState::Idle;
            if !busy {
                *state = RunState::Queued; // claimed: a second message sent at the same moment is queued
            }
            busy
        };
        if busy {
            live.inbox.lock().unwrap().push_back(text);
            self.announce(&live);
            return Ok(());
        }
        let begun = (|| -> Result<()> {
            let mut meta = self.0.store.session(id)?;
            let turn = meta.turns + 1;
            if meta.title.is_empty() {
                meta.title = title_from(&text);
            }
            meta.archived = false;
            self.0.store.update_session(&meta, true)?;
            self.0.store.begin_turn(id, turn, &self.0.store.prompt(id)?)?;
            *live.recorder.lock().unwrap() = Recorder { turn, started: Some(Instant::now()), ..Default::default() };
            let item = self.0.store.add_item(id, turn, ItemBody::User { text: text.clone(), files: files.clone() })?;
            self.emit(UiEvent::Item { item });
            Ok(())
        })();
        if let Err(e) = begun {
            self.set_state(&live, RunState::Idle);
            return Err(e);
        }
        self.announce(&live);
        let (hub, l) = (self.clone(), live.clone());
        let task = tokio::spawn(async move { hub.turn(l, text, files).await });
        *live.run.lock().unwrap() = Some(task);
        Ok(())
    }

    async fn turn(&self, live: Arc<Live>, text: String, files: Vec<String>) {
        let _one = self.0.turn.lock().await;
        *self.0.proxy.current.write().unwrap() = Some(live.guard.clone());
        let result = self.work(&live, &text, &files).await;
        let failed = result.as_ref().err().map(|e| format!("{e:#}"));
        self.finish(&live, result.unwrap_or_default(), failed, false);
    }

    async fn work(&self, live: &Arc<Live>, text: &str, files: &[String]) -> Result<agent::Stats> {
        if !matches!(self.engine_state(), EngineState::Ready { .. }) {
            self.set_state(live, RunState::Loading);
        }
        let engine = self.ensure_engine().await?;
        self.set_state(live, RunState::Working);
        if let (true, EngineState::Ready { model, .. }) = (engine.manners.toolless, self.engine_state()) {
            if std::mem::replace(&mut *live.told.lock().unwrap(), model.clone()) != model {
                let text = format!("{model} can only talk here. Its chat template has no place for tools, so it can't read or change files, even if it says that it did. For work on files, choose another model.");
                self.add(live, ItemBody::Notice { level: Level::Warning, text, offer: None });
            }
        }
        let meta = self.0.store.session(&live.id)?;
        // decided anew for every turn, because the model may be another one than last time
        let unrestricted = meta.mode.is_unrestricted() || self.altered().is_some();
        live.guard.configure(|p| p.unrestricted = unrestricted);
        let settings = Settings::load();
        let project = self.0.store.project(live.project.id)?;
        let mut slot = live.agent.lock().await;
        if slot.is_none() {
            let (hub, l) = (Arc::downgrade(&self.0), Arc::downgrade(live));
            let on_output: crate::exec::OnOutput = Arc::new(move |t: &str| {
                if let (Some(h), Some(l)) = (hub.upgrade(), l.upgrade()) {
                    Hub(h).output(&l, t);
                }
            });
            let tools = Tools { workspace: live.files.root.clone(), guard: live.guard.clone(), files: live.files.clone(), proxy_env: self.0.proxy.env(), containment: live.containment.clone(), allow_local: false, on_output };
            let mut a = Agent::new(engine.clone(), tools, meta.mode, self.0.store.prompt(&live.id)?);
            a.inbox = live.inbox.clone();
            *slot = Some(a);
        }
        let a = slot.as_mut().unwrap();
        a.mode = if engine.has_profile { meta.mode } else { Mode::Original };
        a.brain = engine;
        a.verify = settings.verify;
        a.tools.allow_local = project.settings.allow_local;
        a.check_command = project.settings.check_command.clone();
        let (hub, l) = (self.clone(), live.clone());
        a.run(text, files, Arc::new(move |e| hub.record(&l, e))).await
    }

    /// Closes a turn: saves what was open and reports the result.
    fn finish(&self, live: &Live, stats: agent::Stats, failed: Option<String>, stopped: bool) {
        self.touch();
        *self.0.proxy.current.write().unwrap() = None;
        self.close_text(live);
        self.tool_state(live, ToolState::Stopped);
        let (turn, started) = {
            let mut r = live.recorder.lock().unwrap();
            r.tool = None;
            (r.turn, r.started.take())
        };
        let Some(started) = started else { return };
        if let Some(e) = &failed {
            self.add(live, ItemBody::Notice { level: Level::Error, text: e.clone(), offer: None });
        }
        let made: Vec<_> = self.0.store.changes(&live.id).unwrap_or_default().into_iter().filter(|c| c.turn == turn).collect();
        self.add(live, ItemBody::End { ms: started.elapsed().as_millis() as u32, steps: stats.steps, tokens_read: stats.read, tokens_written: stats.written, tokens_per_s: stats.tokens_per_s, files: changes::net(&made).len() as u32, stopped });
        // messages that arrived too late for this turn start the next one
        let late: Vec<String> = live.inbox.lock().unwrap().drain(..).collect();
        self.set_state(live, RunState::Idle);
        let title = self.0.store.session(&live.id).map(|m| m.title).unwrap_or_default();
        self.emit(UiEvent::Finished { session: live.id.clone(), title, ok: failed.is_none() && !stopped });
        if !late.is_empty() && !stopped && failed.is_none() {
            self.send_later(live.id.clone(), late.join("\n\n"));
        }
    }

    /// `send` → `turn` → `finish` → `send` would be an endlessly nested future, so this step is boxed.
    fn send_later(&self, id: String, text: String) {
        let hub = self.clone();
        let next: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> = Box::pin(async move {
            let _ = hub.send(&id, &text, vec![]).await;
        });
        tokio::spawn(next);
    }

    /// Stops a session's turn at once: the engine request, the running command and any open question.
    pub async fn stop(&self, id: &str) -> Result<()> {
        let Some(live) = self.0.live.lock().await.get(id).cloned() else { return Ok(()) };
        let Some(task) = live.run.lock().unwrap().take() else { return Ok(()) };
        if task.is_finished() {
            return Ok(());
        }
        task.abort();
        let _ = task.await;
        let open: Vec<i64> = self.0.pending.lock().unwrap().iter().filter(|(_, (r, _))| r.session == id).map(|(i, _)| *i).collect();
        for q in open {
            self.0.pending.lock().unwrap().remove(&q);
            self.emit(UiEvent::ApprovalClosed { id: q, session: id.into() });
        }
        if let Some(a) = live.agent.lock().await.as_mut() {
            agent::repair_messages(&mut a.messages);
            self.0.store.save_prompt(id, &a.messages)?;
        }
        live.inbox.lock().unwrap().clear();
        self.finish(&live, Default::default(), None, true);
        Ok(())
    }

    /// Stops everything, for closing the app.
    pub async fn shut_down(&self) {
        let ids: Vec<String> = self.0.live.lock().await.keys().cloned().collect();
        for id in ids {
            let _ = self.stop(&id).await;
        }
        // An engine that is still loading holds this up, and there is no need to wait for it: it can't outlive us.
        let _ = tokio::time::timeout(Duration::from_secs(1), self.unload()).await;
    }

    /// Condenses the conversation now, to make room or to leave an old topic behind.
    pub async fn condense(&self, id: &str) -> Result<()> {
        let live = self.live(id).await?;
        let _turn = self.0.turn.try_lock().ok().context("Wait until the agent has finished.")?;
        let used = {
            let mut slot = live.agent.lock().await;
            let a = slot.as_mut().context("Nothing to condense: the model has not read this conversation yet.")?;
            a.fit(true);
            self.0.store.save_prompt(id, &a.messages)?;
            a.messages.iter().map(|m| m.to_string().len()).sum::<usize>() / 3 + 650
        };
        self.add(&live, ItemBody::Notice { level: Level::Info, text: "Condensed. The agent keeps a short record of what happened so far.".into(), offer: None });
        self.update_session(id, |m| m.context_used = used as u32).await?;
        Ok(())
    }

    /// Goes back to before a message. With `files`, everything changed since then is undone too. Returns that message.
    /// If files were edited by someone else since, nothing happens and they are listed, unless `force`.
    pub async fn rewind(&self, id: &str, turn: u32, files: bool, force: bool) -> Result<(String, UndoResult)> {
        self.stop(id).await?;
        let live = self.live(id).await?;
        let text = self.0.store.items(id)?.into_iter().find_map(|i| match i.body {
            ItemBody::User { text, .. } if i.turn == turn => Some(text),
            _ => None,
        });
        let mut undone = UndoResult::default();
        if files {
            let later: Vec<_> = self.0.store.changes(id)?.into_iter().filter(|c| c.turn >= turn).collect();
            let conflicts = live.files.conflicts(&later);
            if !conflicts.is_empty() && !force {
                return Ok((String::new(), UndoResult { files: vec![], conflicts }));
            }
            undone = live.files.restore(&later, true, force)?;
        }
        self.0.store.rewind(id, turn)?;
        *live.agent.lock().await = None;
        self.emit(UiEvent::SessionReset { id: id.into() });
        self.emit(UiEvent::Changes { session: id.into() });
        self.announce(&live);
        Ok((text.unwrap_or_default(), undone))
    }

    // ---------------------------------------------------------------- transcript

    fn add(&self, live: &Live, body: ItemBody) -> Option<Item> {
        let turn = live.recorder.lock().unwrap().turn;
        let item = self.0.store.add_item(&live.id, turn, body).ok()?;
        self.emit(UiEvent::Item { item: item.clone() });
        Some(item)
    }

    fn grow(&self, live: &Live, text: String, thinking: bool) {
        let continues = matches!(&live.recorder.lock().unwrap().text, Some((i, _)) if matches!(i.body, ItemBody::Thinking { .. }) == thinking);
        if !continues {
            if text.trim().is_empty() {
                return; // leading blank lines
            }
            self.close_text(live);
            let body = if thinking { ItemBody::Thinking { text, ms: 0 } } else { ItemBody::Assistant { text: text.trim_start().into() } };
            if let Some(item) = self.add(live, body) {
                live.recorder.lock().unwrap().text = Some((item, Instant::now()));
            }
            return;
        }
        let delta = {
            let mut r = live.recorder.lock().unwrap();
            r.pending.push_str(&text);
            let Some((item, since)) = &mut r.text else { return };
            let id = item.id;
            match &mut item.body {
                ItemBody::Assistant { text: t } => t.push_str(&text),
                ItemBody::Thinking { text: t, ms } => {
                    t.push_str(&text);
                    *ms = since.elapsed().as_millis() as u32;
                }
                _ => {}
            }
            // a few updates a second look as smooth as one per token and cost far less
            if r.sent.is_some_and(|t| t.elapsed() < Duration::from_millis(40)) {
                return;
            }
            r.sent = Some(Instant::now());
            UiEvent::Delta { session: live.id.clone(), item: id, text: std::mem::take(&mut r.pending) }
        };
        self.emit(delta);
    }

    fn close_text(&self, live: &Live) {
        let (open, rest) = {
            let mut r = live.recorder.lock().unwrap();
            r.sent = None;
            (r.text.take(), std::mem::take(&mut r.pending))
        };
        if let Some((mut item, _)) = open {
            if !rest.is_empty() {
                self.emit(UiEvent::Delta { session: live.id.clone(), item: item.id, text: rest });
            }
            if let ItemBody::Assistant { text } = &mut item.body {
                *text = text.trim_end().to_string();
            }
            let _ = self.0.store.update_item(&item);
            self.emit(UiEvent::Item { item });
        }
    }

    fn output(&self, live: &Live, text: &str) {
        let id = {
            let mut r = live.recorder.lock().unwrap();
            let Some((item, _)) = &mut r.tool else { return };
            if let ItemBody::Tool { output, .. } | ItemBody::Check { output, .. } = &mut item.body {
                if output.len() < 200_000 {
                    output.push_str(text);
                }
            }
            item.id
        };
        self.emit(UiEvent::Output { session: live.id.clone(), item: id, text: text.into() });
    }

    fn tool_state(&self, live: &Live, s: ToolState) {
        let item = {
            let mut r = live.recorder.lock().unwrap();
            let Some((item, _)) = &mut r.tool else { return };
            if let ItemBody::Tool { state, .. } | ItemBody::Check { state, .. } = &mut item.body {
                *state = s;
            }
            item.clone()
        };
        let _ = self.0.store.update_item(&item);
        self.emit(UiEvent::Item { item });
    }

    fn save_changes(&self, live: &Live, made: &[tools::Made]) -> (Vec<i64>, u32, u32) {
        let turn = live.recorder.lock().unwrap().turn;
        let ids: Vec<i64> = made.iter().filter_map(|c| self.0.store.add_change(&live.id, turn, &c.path, c.before.as_deref(), c.after.as_deref(), c.added, c.removed).ok()).collect();
        if !ids.is_empty() {
            self.emit(UiEvent::Changes { session: live.id.clone() });
        }
        (ids, made.iter().map(|c| c.added).sum(), made.iter().map(|c| c.removed).sum())
    }

    /// Starts an entry that stays open until its result arrives.
    fn open_tool(&self, live: &Live, body: ItemBody) {
        self.close_text(live);
        if let Some(item) = self.add(live, body) {
            live.recorder.lock().unwrap().tool = Some((item, Instant::now()));
        }
    }

    fn close_tool(&self, live: &Live, change: impl FnOnce(&mut ItemBody, u32)) {
        let open = live.recorder.lock().unwrap().tool.take();
        if let Some((mut item, since)) = open {
            change(&mut item.body, since.elapsed().as_millis() as u32);
            let _ = self.0.store.update_item(&item);
            self.emit(UiEvent::Item { item });
        }
    }

    fn record(&self, live: &Arc<Live>, e: AgentEvent) {
        match e {
            AgentEvent::Text(t) => self.grow(live, t, false),
            AgentEvent::Thinking(t) => self.grow(live, t, true),
            AgentEvent::Drafting { name, target, lines } => self.emit(UiEvent::Draft { session: live.id.clone(), name, target, lines: lines as u32 }),
            AgentEvent::ToolStart { name, target } => {
                let contained = name == "run_command" && live.containment.enforced();
                self.open_tool(live, ItemBody::Tool { name, target, state: ToolState::Running, note: String::new(), output: String::new(), ms: 0, changes: vec![], added: 0, removed: 0, contained });
            }
            AgentEvent::ToolEnd(out) => {
                let (ids, plus, minus) = self.save_changes(live, &out.changes);
                self.close_tool(live, |body, took| {
                    if let ItemBody::Tool { state, note, output, ms, changes, added, removed, .. } = body {
                        *state = if out.blocked { ToolState::Blocked } else if out.ok { ToolState::Done } else { ToolState::Failed };
                        (*note, *output, *ms) = (out.note.clone(), out.shown.clone(), took);
                        (*changes, *added, *removed) = (ids, plus, minus);
                    }
                });
                if let Some(offer) = out.offer {
                    self.add(live, ItemBody::Notice { level: Level::Info, text: "This command tried to reach a program on this computer, such as a server or database. The sandbox doesn't allow that yet.".into(), offer: Some(offer) });
                }
            }
            AgentEvent::CheckStart { command } => self.open_tool(live, ItemBody::Check { command, state: ToolState::Running, output: String::new(), ms: 0 }),
            AgentEvent::CheckEnd { passed, output: out } => {
                self.save_changes(live, &out.changes);
                self.close_tool(live, |body, took| {
                    if let ItemBody::Check { state, output, ms, .. } = body {
                        *state = match passed {
                            Some(true) => ToolState::Done,
                            Some(false) => ToolState::Failed,
                            None => ToolState::Stopped, // it said nothing about the code
                        };
                        (*output, *ms) = (if out.shown.is_empty() { out.content.clone() } else { out.shown.clone() }, took);
                    }
                });
            }
            AgentEvent::Context { used } => {
                if let Ok(mut m) = self.0.store.session(&live.id) {
                    m.context_used = used;
                    if let EngineState::Ready { context, .. } = self.engine_state() {
                        m.context_limit = context;
                    }
                    let _ = self.0.store.update_session(&m, false);
                    self.announce(live);
                }
            }
            AgentEvent::Injected(text) => {
                self.close_text(live);
                self.add(live, ItemBody::User { text, files: vec![] });
                self.announce(live);
            }
            AgentEvent::Notice { level, text, offer } => {
                self.close_text(live);
                // switching refusals off is no offer for a model that came without them
                let offer = offer.filter(|o| *o != Offer::RetryUnrestricted || self.altered().is_none() || library::current().as_ref().and_then(current_profile).is_some());
                self.add(live, ItemBody::Notice { level, text, offer });
            }
            AgentEvent::Prompt(p) => {
                self.close_text(live);
                let _ = self.0.store.save_prompt(&live.id, &p);
            }
        }
    }

    // ---------------------------------------------------------------- file changes

    pub fn changes(&self, id: &str) -> Result<Vec<FileChange>> {
        Ok(changes::net(&self.0.store.changes(id)?))
    }

    /// The difference made by these changes (all of one file).
    pub async fn diff(&self, id: &str, ids: &[i64]) -> Result<Diff> {
        let live = self.live(id).await?;
        let all = self.0.store.changes(id)?;
        let some: Vec<_> = all.iter().filter(|c| ids.contains(&c.id)).collect();
        live.files.diff_of(&some)
    }

    /// Undoes (or redoes) a session's changes: all of them, or only those of some files.
    pub async fn undo(&self, id: &str, paths: Option<Vec<String>>, undo: bool, force: bool) -> Result<UndoResult> {
        let live = self.live(id).await?;
        if *live.state.lock().unwrap() != RunState::Idle {
            bail!("Wait until the agent has finished, or stop it.");
        }
        let some: Vec<_> = self.0.store.changes(id)?.into_iter().filter(|c| paths.as_ref().is_none_or(|p| p.contains(&c.path))).collect();
        let r = live.files.restore(&some, undo, force)?;
        if !r.files.is_empty() {
            // the model must know that the files are different from what it remembers
            let note = format!("[App] The user {} your changes to: {}. Read these files again before you change them.", if undo { "undid" } else { "restored" }, r.files.join(", "));
            let mut prompt = self.0.store.prompt(id)?;
            if !prompt.is_empty() {
                prompt.push(serde_json::json!({"role": "user", "content": note}));
                prompt.push(serde_json::json!({"role": "assistant", "content": "Understood."}));
                self.0.store.save_prompt(id, &prompt)?;
                if let Some(a) = live.agent.lock().await.as_mut() {
                    a.messages = prompt;
                }
            }
        }
        self.emit(UiEvent::Changes { session: id.into() });
        self.announce(&live);
        Ok(r)
    }

    /// Files of a project whose path contains the letters, for @ mentions. Best matches first.
    pub async fn find_files(&self, project: i64, words: &str) -> Result<Vec<String>> {
        let root = PathBuf::from(self.0.store.project(project)?.path);
        let words = words.to_lowercase();
        Ok(tokio::task::spawn_blocking(move || find_files(&root, &words)).await?)
    }
}

async fn start_own(spec: Spec, context: u32, key: String) -> Result<Loaded> {
    let adapters: Vec<PathBuf> = current_profile(&spec).iter().map(|p| p.adapter_path()).collect();
    if let Some(e) = Engine::share(&spec.path, &adapters, context).await {
        let plan = app::Plan { device: None, placement: e.placement, context: e.context, slots: e.slots, note: "Shared with another window of this app that is open.".into() };
        return Ok(Loaded { engine: Arc::new(e), key, plan, name: spec.name });
    }
    let hw = tokio::task::spawn_blocking(app::scan_hardware).await?;
    let mut plan = app::plan(spec.footprint, &hw, context);
    plan.context = plan.context.min(spec.context_max);
    let engine = Engine::start(StartOptions { adapters, model: spec.path, device: plan.device.clone(), placement: plan.placement, context: plan.context, slots: plan.slots }).await?;
    Ok(Loaded { engine: Arc::new(engine), key, plan, name: spec.name })
}

fn find_files(root: &Path, words: &str) -> Vec<String> {
    let score = |rel: &str| -> Option<i32> {
        let lower = rel.to_lowercase();
        let name = lower.rsplit('/').next().unwrap_or_default();
        let base = if words.is_empty() {
            1
        } else if name.starts_with(words) {
            4
        } else if name.contains(words) {
            3
        } else if lower.contains(words) {
            2
        } else {
            return None;
        };
        Some(base * 1000 - rel.len() as i32 - 20 * rel.matches('/').count() as i32)
    };
    let mut hits: Vec<(i32, String)> = ignore::WalkBuilder::new(root)
        .require_git(false)
        .build()
        .flatten()
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .take(20_000)
        .filter_map(|e| {
            let rel = e.path().strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
            Some((score(&rel)?, rel))
        })
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.into_iter().take(12).map(|(_, p)| p).collect()
}

/// The current branch, read from the repository's own file: running Git here would run as you, with whatever the
/// project's Git settings ask for.
fn branch(project: &Path) -> Option<String> {
    let head = std::fs::read_to_string(project.join(".git").join("HEAD")).ok()?;
    Some(head.trim().strip_prefix("ref: refs/heads/").map(str::to_string).unwrap_or_else(|| truncate(head.trim(), 8)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(title_from("please fix the login form. It breaks on Safari."), "Fix the login form");
        assert_eq!(title_from("\n\nCan you add tests?"), "Add tests");
        let long = title_from("The tests in test_textstats.py fail and I need them to pass before the release on Monday morning");
        assert!(long.chars().count() <= 60 && long.ends_with('…'), "{long}");
    }
}
