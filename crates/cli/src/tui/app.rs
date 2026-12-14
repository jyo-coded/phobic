//! A session in the terminal: one loop for keys, for what the core reports, and for what moves.
//!
//! Nothing here waits. Work that takes time runs beside it and sends its result into the same queue, so you can always
//! type, stop and answer.

use std::collections::{HashSet, VecDeque};
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use phobic_core::guard::{Answer, ApprovalRequest};
use phobic_core::hub::{EngineState, Hub, RunState, SessionView, UiEvent};
use phobic_core::policy::{Permission, Verdict};
use phobic_core::refusals::{Altered, Stance};
use phobic_core::settings::Settings;
use phobic_core::store::{Item, ItemBody, Project, SessionMeta, ToolState};
use phobic_core::{app as core_app, library, sandbox, Mode};
use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use super::caps::Caps;
use super::editor::{Did, Editor};
use super::eye::Eye;
use super::md::Markdown;
use super::menu::{Form, Menu};
use super::mind::{Mind, Mood};
use super::screen::Screen;
use super::style::Line;
use super::themes::{self, Look};
use super::act;
use crate::{commands, ops, report, view};

type Later = Box<dyn FnOnce(&mut App) + Send>;
pub enum Msg {
    Keys(Vec<Event>),
    Core(UiEvent),
    Then(Later),
}

/// How it begins
#[derive(Default)]
pub struct Begin {
    pub message: Option<String>,
    /// A session to continue
    pub open: Option<String>,
    pub off: bool,
    pub permission: Option<Permission>,
}

pub struct Session {
    pub meta: SessionMeta,
    pub check: Option<String>,
    pub branch: Option<String>,
}

/// The answer as it is written
pub struct Stream {
    id: i64,
    pub md: Markdown,
    /// The line that is not finished yet
    pub tail: String,
    all: String,
    /// When letters came, and how many: the newest still settle
    pub fresh: VecDeque<(Instant, usize)>,
}

/// Longer work outside of a conversation
pub struct Job {
    pub title: String,
    pub stage: String,
    pub note: String,
    pub done: u64,
    pub total: u64,
    /// Counted in bytes, not in steps
    pub bytes: bool,
    /// (which step it is at, how many there are)
    pub step: (usize, usize),
    pub began: Instant,
    /// How much was there already when the bytes began to come, and when that was: a download that goes on has a head start
    pub from: Option<(u64, Instant)>,
    pub stop: tokio::task::AbortHandle,
}

pub struct Asking {
    pub request: ApprovalRequest,
    pub at: usize,
    /// You say no, and perhaps why
    pub note: Option<Editor>,
    pub since: Instant,
}

/// What can complete the word you are typing
#[derive(Clone, PartialEq)]
pub struct Hint {
    pub put: String,
    pub name: String,
    pub about: String,
    /// Choosing it is enough: nothing more has to be typed
    pub whole: bool,
}

/// What the model or a program sent: the last bytes, and how many in each tenth of a second
#[derive(Default)]
pub struct Flow {
    pub slots: VecDeque<u32>,
    slot: u128,
    pub last: Vec<u8>,
}
impl Flow {
    pub const N: usize = 24;
    pub fn slide(&mut self, since: Duration) {
        let now = since.as_millis() / 100;
        for _ in 0..now.saturating_sub(self.slot).min(Flow::N as u128) {
            self.slots.push_back(0);
        }
        while self.slots.len() > Flow::N {
            self.slots.pop_front();
        }
        self.slot = now;
    }
    fn took(&mut self, text: &str, since: Duration) {
        self.slide(since);
        if let Some(l) = self.slots.back_mut() {
            *l += text.len() as u32;
        }
        self.last.extend(text.as_bytes().iter().rev().take(8).rev());
        let n = self.last.len().saturating_sub(8);
        self.last.drain(..n);
    }
    pub fn quiet(&self) -> bool {
        self.slots.iter().all(|s| *s == 0)
    }
}

pub struct App {
    pub caps: Caps,
    pub screen: Screen,
    pub look: Look,
    pub settings: Settings,
    pub hub: Option<Hub>,
    tx: UnboundedSender<Msg>,
    pub dir: PathBuf,
    pub project: Option<Project>,
    pub session: Option<Session>,
    /// For the session you are in, or the one your first message opens
    pub permission: Permission,
    pub mode: Mode,
    pub state: RunState,
    pub queued: Vec<String>,
    pub engine: EngineState,
    pub model: String,
    /// It came without (most of) its refusals: there is nothing to switch, and the guard is as strict as with refusals off
    pub altered: Option<Altered>,
    /// There is an abliteration file for the model in use, so the refusal switch really does something
    pub switchable: bool,
    /// The strength that the abliteration file is meant to be used with
    pub recommended: Option<f32>,
    pub ready: bool,
    pub held: Option<bool>,

    above: Vec<Line>,
    pub stream: Option<Stream>,
    pub thinking: Option<(i64, usize)>,
    pub tool: Option<Item>,
    pub output: String,
    pub draft: Option<(String, String, u32)>,
    pub last_output: Option<(String, String)>,
    pub last_answer: String,
    /// The last step as you would type it
    pub echo: String,
    pub speed: f32,
    pub words: usize,
    pub began: Instant,
    links: HashSet<i64>,
    /// The last thing printed was a step: an answer keeps its distance
    stepped: bool,

    pub input: Editor,
    pub hints: Vec<Hint>,
    pub hint: usize,
    asked_files: u32,
    pub asks: VecDeque<Asking>,
    pub menu: Option<Menu>,
    pub form: Option<Form>,
    pub job: Option<Job>,
    pub toast: Option<(Line, Instant)>,
    waiting: Vec<Later>,

    pub mind: Mind,
    pub eye: Eye,
    /// The size of a character in points, if this terminal can show pictures
    pub pictures: Option<(u16, u16)>,
    /// The large eye of the beginning, and which of its texts it has
    pub big: Option<(u128, Eye)>,
    pub hang: Option<super::draw::Hang>,
    painted: Instant,
    pub flow: Flow,
    pub start: Instant,
    pub intro: Option<Instant>,
    pub zap: Option<Instant>,
    pub reader: Option<super::draw::Reader>,
    /// Columns where you type and where the answer is being written, for the eye
    pub caret: f32,
    pub pen: f32,

    armed: Option<(KeyCode, Instant)>,
    woken: Option<Instant>,
    focused: bool,
    dirty: bool,
    drawn: Instant,
    wake: Option<Instant>,
    done: bool,
    taskbar: bool,
}

/// At most about thirty pictures a second, however fast the model is
const FRAME: Duration = Duration::from_millis(33);

pub async fn run(caps: Caps, begin: Begin) -> Result<()> {
    let (tx, mut rx) = unbounded_channel();
    let keys = tx.clone();
    let mut app = App::new(caps, tx)?;
    std::thread::spawn(move || {
        while let Ok(first) = event::read() {
            let mut batch = vec![first];
            // what is pasted arrives as a burst of keys in a Windows console: keep it together
            let pause = |n: usize| Duration::from_millis(if n > 3 { 8 } else { 0 });
            while batch.len() < 200_000 && event::poll(pause(batch.len())).unwrap_or(false) {
                match event::read() {
                    Ok(e) => batch.push(e),
                    Err(_) => return,
                }
            }
            if keys.send(Msg::Keys(batch)).is_err() {
                return;
            }
        }
    });
    app.draw()?;
    app.connect(begin);

    while !app.done {
        let due = if app.dirty { Some(app.drawn + FRAME) } else { app.wake };
        let mut soon = false;
        tokio::select! {
            biased;
            m = rx.recv() => {
                let mut next = m;
                while let Some(m) = next {
                    soon |= matches!(m, Msg::Keys(_));
                    app.handle(m);
                    next = rx.try_recv().ok();
                }
                app.dirty = true;
            }
            _ = tokio::time::sleep_until(due.unwrap_or_else(|| Instant::now() + Duration::from_secs(3600)).into()) => {}
        }
        // what you type is shown at once, everything else with the next picture
        if soon || due.is_some_and(|d| Instant::now() >= d) {
            app.draw()?;
        }
    }
    app.leave().await;
    Ok(())
}

impl App {
    fn new(caps: Caps, tx: UnboundedSender<Msg>) -> Result<App> {
        let settings = Settings::load();
        let now = Instant::now();
        let dir = phobic_core::policy::plain(std::fs::canonicalize(std::env::current_dir()?)?);
        let mut app = App {
            caps,
            screen: Screen::open(caps)?,
            look: Look::terminal(false),
            permission: settings.permission,
            hub: None,
            tx,
            dir,
            project: None,
            session: None,
            mode: Mode::Original,
            state: RunState::Idle,
            queued: vec![],
            engine: EngineState::Off,
            model: String::new(),
            altered: None,
            switchable: false,
            recommended: None,
            ready: false,
            held: None,
            above: vec![],
            stream: None,
            thinking: None,
            tool: None,
            output: String::new(),
            draft: None,
            last_output: None,
            last_answer: String::new(),
            echo: String::new(),
            speed: 0.0,
            words: 0,
            began: now,
            links: HashSet::new(),
            stepped: false,
            input: Editor::default(),
            hints: vec![],
            hint: 0,
            asked_files: 0,
            asks: VecDeque::new(),
            menu: None,
            form: None,
            job: None,
            toast: None,
            waiting: vec![],
            mind: Mind::new(phobic_core::store::now_ms() as u32),
            eye: Eye::new(20, false, "…"),
            pictures: None,
            big: None,
            hang: None,
            painted: now - FRAME * 4,
            flow: Flow::default(),
            start: now,
            intro: None,
            zap: None,
            reader: None,
            caret: 0.0,
            pen: 0.0,
            armed: None,
            woken: None,
            focused: true,
            dirty: true,
            drawn: now - FRAME,
            wake: None,
            done: false,
            taskbar: std::env::var("WT_SESSION").is_ok(),
            settings,
        };
        if caps.depth == super::style::Depth::True && caps.unicode && caps.live && phobic_core::paths::var("NO_PICTURES").is_none() {
            let (cell, typed) = super::caps::pictures();
            app.pictures = cell;
            if !typed.is_empty() {
                let _ = app.tx.send(Msg::Keys(typed));
            }
        }
        app.dress();
        let name = app.dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        app.screen.title(&format!("{} · {name}", crate::brand::TITLE));
        if app.moves() && app.screen.height >= 20 && app.screen.width >= 70 {
            app.intro = Some(now);
        } else {
            let b = app.banner();
            app.say(b);
        }
        let t = app.now();
        app.mind.view(Stance::Unknown, t);
        Ok(app)
    }

    /// Milliseconds since the start
    pub fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }
    /// Pictures may move: the terminal can, and you want it
    pub fn moves(&self) -> bool {
        self.caps.motion && !self.settings.effects.calm
    }
    pub fn width(&self) -> usize {
        self.screen.room().min(118)
    }
    pub fn busy(&self) -> bool {
        self.state != RunState::Idle
    }

    /// Takes the look and the eye from the settings.
    pub fn dress(&mut self) {
        let fx = &self.settings.effects;
        let light = std::env::var("COLORFGBG").is_ok_and(|v| v.rsplit(';').next().is_some_and(|b| matches!(b, "7" | "15"))) || phobic_core::paths::var("BACKGROUND").is_some_and(|v| v == "light");
        let theme = themes::named(&fx.scheme).or_else(|| themes::named(if light { "whitegold" } else { "blackmoney" }));
        self.look = match theme {
            Some(t) if fx.theme && self.caps.depth > super::style::Depth::Basic => t.look(light),
            _ => Look::terminal(light),
        };
        // the range of the desktop app's size, in columns; a low window gets a smaller one
        let cols = (30 + fx.width.saturating_sub(140) as usize * 22 / 300).min(self.screen.width * 2 / 5).min(self.screen.height * 32 / 30).max(18);
        let cell = self.cell();
        if self.eye.cols != cols || self.eye.fine.is_some() != cell.is_some() {
            let text = if self.last_answer.is_empty() { include_str!("app.rs").chars().skip(400).take(3000).collect() } else { self.last_answer.clone() };
            self.eye = Eye::best(cols, false, &text, cell);
        }
        (self.mind.still, self.mind.lively, self.mind.scans) = (!self.moves(), fx.idle, fx.scan);
        self.dirty = true;
    }

    /// Prints lines into the conversation.
    pub fn say(&mut self, lines: Vec<Line>) {
        self.above.extend(lines);
        self.dirty = true;
    }
    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((Line::of(text, self.look.s(self.look.accent)), Instant::now()));
        self.dirty = true;
    }
    pub fn error(&mut self, e: &anyhow::Error) {
        let l = view::notice(phobic_core::store::Level::Error, &format!("{e:#}"), None, self.width(), &self.look);
        self.say(l);
        let now = self.now();
        self.mind.show(Mood::Failed, now);
    }

    /// Runs work beside the loop. Its result comes back here.
    pub fn go<T: Send + 'static>(&self, work: impl Future<Output = T> + Send + 'static, then: impl FnOnce(&mut App, T) + Send + 'static) -> tokio::task::AbortHandle {
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = work.await;
            let _ = tx.send(Msg::Then(Box::new(move |a| then(a, r))));
        })
        .abort_handle()
    }
    /// The same for work that may fail: then you are told.
    pub fn attempt<T: Send + 'static>(&self, work: impl Future<Output = Result<T>> + Send + 'static, then: impl FnOnce(&mut App, T) + Send + 'static) -> tokio::task::AbortHandle {
        self.go(work, |a, r| match r {
            Ok(v) => then(a, v),
            Err(e) => a.error(&e),
        })
    }
    /// A way to report from other threads
    pub fn sender(&self) -> impl Fn(Later) + Send + Sync + 'static {
        let tx = self.tx.clone();
        move |f| drop(tx.send(Msg::Then(f)))
    }

    // ---------------------------------------------------------------- the core

    fn connect(&mut self, begin: Begin) {
        let tx = self.tx.clone();
        let start = async move { Hub::start(Arc::new(move |e| drop(tx.send(Msg::Core(e))))).await };
        self.go(start, move |a, r| match r {
            Ok(hub) => {
                a.hub = Some(hub);
                if let Some(p) = begin.permission {
                    a.permission = p;
                }
                if begin.off {
                    act::set_mode(a, true, None);
                }
                match begin.open {
                    Some(id) => act::open_session(a, id, begin.message),
                    None => {
                        if let Some(m) = begin.message {
                            a.submit(m);
                        }
                    }
                }
                for f in std::mem::take(&mut a.waiting) {
                    f(a);
                }
                a.remember();
            }
            Err(e) => a.error(&e.context("The core could not start")),
        });
        self.refresh();
    }

    /// Asks again what is installed and how commands are held.
    pub fn refresh(&mut self) {
        self.go(
            async {
                tokio::task::spawn_blocking(|| {
                    let s = Settings::load();
                    (core_app::status(), sandbox::status().enforced && !s.sandbox_off, s)
                })
                .await
            },
            |a, r| {
                let Ok((st, held, s)) = r else { return };
                let external = !s.engine_url.trim().is_empty();
                a.model = if external { if s.engine_model.is_empty() { "your own engine".into() } else { s.engine_model.clone() } } else { st.model_name.clone().unwrap_or_default() };
                (a.ready, a.held, a.settings) = (st.ready, Some(held), s);
                (a.switchable, a.recommended) = (st.profile.is_some(), st.profile.as_ref().map(|p| p.recommended));
                // which model another engine has shows when it is connected
                if !external || !matches!(a.engine, EngineState::Ready { .. }) {
                    a.came_without(st.altered);
                }
                a.dress();
            },
        );
    }

    /// The strength, if refusals are switched off here. A session remembers that it wants them off, but without a file for
    /// the model in use nothing is switched, and then it isn't said either.
    pub fn off(&self) -> Option<f32> {
        if let Mode::Unrestricted(s) = self.mode { Some(s).filter(|_| self.switchable) } else { None }
    }

    /// What the refusal switch really is at
    pub fn stance(&self) -> Stance {
        Stance::of(self.mode, self.recommended, self.altered.is_some(), !self.model.is_empty() && self.settings.engine_url.trim().is_empty())
    }

    /// The model in use came without (most of) its refusals, or not.
    pub fn came_without(&mut self, x: Option<Altered>) {
        self.altered = x;
    }

    /// Earlier messages of this folder, from the history both apps share.
    fn remember(&mut self) {
        let (Some(hub), dir) = (self.hub.clone(), self.dir.display().to_string()) else { return };
        self.go(
            async move {
                tokio::task::spawn_blocking(move || -> Result<Vec<String>> {
                    let store = hub.store();
                    let Some(p) = store.projects()?.into_iter().find(|p| p.path.eq_ignore_ascii_case(&dir)) else { return Ok(vec![]) };
                    let mut out = vec![];
                    for s in store.sessions()?.into_iter().filter(|s| s.project == p.id && s.turns > 0).take(12) {
                        let mut mine: Vec<String> = store.items(&s.id)?.into_iter().filter_map(|i| if let ItemBody::User { text, .. } = i.body { Some(text) } else { None }).collect();
                        mine.extend(out);
                        out = mine;
                    }
                    Ok(out)
                })
                .await
            },
            |a, r| {
                if let Ok(Ok(mut past)) = r {
                    past.append(&mut a.input.past);
                    a.input.past = past;
                }
            },
        );
    }

    /// Does something once the core is there.
    pub fn with_hub(&mut self, f: impl FnOnce(&mut App, Hub) + Send + 'static) {
        match self.hub.clone() {
            Some(h) => f(self, h),
            None => self.waiting.push(Box::new(move |a| {
                if let Some(h) = a.hub.clone() {
                    f(a, h)
                }
            })),
        }
    }
    pub fn with_project(&mut self, f: impl FnOnce(&mut App, Hub, Project) + Send + 'static) {
        self.with_hub(|a, hub| {
            if a.project.is_none() {
                if let Err(e) = ops::fit_for_work(&a.dir) {
                    return a.error(&e);
                }
                match hub.open_project(&a.dir) {
                    Ok(p) => a.project = Some(p),
                    Err(e) => return a.error(&e),
                }
            }
            let p = a.project.clone().unwrap();
            f(a, hub, p)
        });
    }
    /// A session is only made when there is something to put into it: looking around leaves no empty ones behind.
    pub fn with_session(&mut self, f: impl FnOnce(&mut App, Hub, String) + Send + 'static) {
        self.with_project(|a, hub, project| {
            if let Some(s) = &a.session {
                let id = s.meta.id.clone();
                return f(a, hub, id);
            }
            let (h, permission, mode) = (hub.clone(), a.permission, a.mode);
            a.attempt(
                async move {
                    let v = h.create_session(project.id).await?;
                    if v.meta.permission != permission {
                        h.set_permission(&v.meta.id, permission).await?;
                    }
                    if let Mode::Unrestricted(s) = mode {
                        h.set_mode(&v.meta.id, true, Some(s)).await?;
                    }
                    h.view(&v.meta.id).await
                },
                |a, v| {
                    let id = v.meta.id.clone();
                    a.enter(v);
                    f(a, hub, id)
                },
            );
        });
    }
    /// From now on this session is the one on screen.
    pub fn enter(&mut self, v: SessionView) {
        (self.permission, self.mode, self.state, self.queued) = (v.meta.permission, v.meta.mode, v.state, v.queued);
        self.held = Some(v.uncontained.is_none());
        self.project = Some(v.project.clone());
        self.session = Some(Session { meta: v.meta, check: v.check, branch: v.branch });
        (self.stream, self.tool, self.draft, self.thinking) = (None, None, None, None);
        self.dirty = true;
    }

    /// Loads the model while you type, so that it is usually ready when you press Enter. Says first what that takes.
    fn wake_model(&mut self) {
        if !self.ready || !matches!(self.engine, EngineState::Off) || self.woken.is_some_and(|t| t.elapsed() < Duration::from_secs(20)) {
            return;
        }
        self.woken = Some(Instant::now());
        let context = self.settings.context;
        let external = !self.settings.engine_url.trim().is_empty();
        self.with_hub(move |a, hub| {
            let look = async move {
                if external {
                    return None;
                }
                let hw = ops::hardware().await.ok()?;
                Some(report::need(&library::current()?, &hw, context))
            };
            a.go(look, move |a, n| {
                if let Some(n) = n {
                    let l = Line::of("· ", a.look.dim()).add(format!("Loading {}: {}", a.model, n.words()), a.look.dim());
                    a.say(l.wrap(a.width(), 2));
                    if n.tight() {
                        let l = view::notice(phobic_core::store::Level::Warning, &n.plan.note, None, a.width(), &a.look);
                        a.say(l);
                    }
                }
                // a failure is shown when it comes as the engine's state
                a.go(async move { hub.ensure_engine().await.map(drop) }, |_, _| {});
            });
        });
    }

    fn handle(&mut self, m: Msg) {
        match m {
            Msg::Keys(batch) => self.keys(batch),
            Msg::Core(e) => self.core(e),
            Msg::Then(f) => f(self),
        }
    }

    fn mine(&self, session: &str) -> bool {
        self.session.as_ref().is_some_and(|s| s.meta.id == session)
    }

    fn core(&mut self, e: UiEvent) {
        let about = match &e {
            UiEvent::Session { meta, .. } => Some(&meta.id),
            UiEvent::Item { item } => Some(&item.session),
            UiEvent::Delta { session, .. } | UiEvent::Output { session, .. } | UiEvent::Draft { session, .. } | UiEvent::ApprovalClosed { session, .. } | UiEvent::Changes { session } | UiEvent::Finished { session, .. } => Some(session),
            UiEvent::Approval { request } => Some(&request.session),
            UiEvent::SessionReset { id } | UiEvent::SessionGone { id } => Some(id),
            UiEvent::Guard { event } => event.session.as_ref(),
            UiEvent::Engine { .. } | UiEvent::Project { .. } => None,
        };
        if about.is_some_and(|s| !self.mine(s)) {
            return;
        }
        let now = self.now();
        self.mind.hear(&e, now);
        let (w, look) = (self.width(), self.look);
        match e {
            UiEvent::Engine { engine } => self.engine_changed(engine),
            UiEvent::Session { meta, state, queued } => {
                if state == RunState::Working && self.state != RunState::Working && self.state != RunState::Waiting {
                    self.words = 0;
                }
                (self.permission, self.mode, self.state, self.queued) = (meta.permission, meta.mode, state, queued);
                if let Some(s) = &mut self.session {
                    s.meta = meta;
                }
            }
            UiEvent::Item { item } => self.item(item),
            UiEvent::Delta { item, text, .. } => {
                self.took(&text);
                self.words += text.split_whitespace().count();
                if self.stream.as_ref().is_some_and(|s| s.id == item) {
                    self.grow(&text);
                } else if let Some((id, n)) = &mut self.thinking {
                    if *id == item {
                        *n += text.split_whitespace().count();
                    }
                }
            }
            UiEvent::Output { text, .. } => {
                self.took(&text);
                self.output.push_str(&text);
                let cut = self.output.len().saturating_sub(60_000);
                if cut > 0 {
                    let at = (cut..self.output.len()).find(|i| self.output.is_char_boundary(*i)).unwrap_or(0);
                    self.output.drain(..at);
                }
            }
            UiEvent::Draft { name, target, lines, .. } => self.draft = Some((name, target, lines)),
            UiEvent::Approval { request } => {
                self.asks.push_back(Asking { request, at: 0, note: None, since: Instant::now() });
                (self.hints, self.reader) = (vec![], None);
                self.ring();
            }
            UiEvent::ApprovalClosed { id, .. } => self.asks.retain(|a| a.request.id != id),
            UiEvent::Guard { event } if event.layer == "network" && event.verdict != Verdict::Ask && self.links.insert(event.id) => {
                let (word, c) = if event.verdict == Verdict::Deny { ("refused", look.bad) } else { ("connected", look.ok) };
                let mut l = Line::of("↔ ", look.s(c).bold()).add(format!("{word} "), look.dim()).add(event.target.clone(), look.text());
                if event.verdict == Verdict::Deny {
                    l = l.add(format!("  {}", event.reason), look.dim());
                }
                self.say(vec![l.cut(w)]);
            }
            UiEvent::Finished { .. } => {
                (self.tool, self.draft, self.thinking) = (None, None, None);
                self.asks.clear();
                if !self.focused && self.began.elapsed() > Duration::from_secs(8) {
                    self.ring();
                }
            }
            UiEvent::SessionGone { .. } => {
                self.session = None;
                self.state = RunState::Idle;
            }
            _ => {}
        }
    }

    /// The bell, when you are looking at another window: the terminal marks its tab or taskbar button.
    fn ring(&mut self) {
        if !self.focused {
            self.screen.signal("\x07");
        }
    }

    fn engine_changed(&mut self, e: EngineState) {
        let look = self.look;
        match &e {
            EngineState::Ready { model, seconds, context, placement, external, note, .. } => {
                self.model = model.clone();
                if *external {
                    self.came_without(core_app::altered_outside(model));
                }
                let how = if *external { "connected".into() } else if *seconds < 0.05 { format!("shared with the app that is open, {context} tokens") } else { format!("ready in {seconds:.1} s, {}, {context} tokens", report::place(*placement)) };
                self.say(Line::of("· ", look.dim()).add(format!("{model}: {how}"), look.dim()).wrap(self.width(), 2));
                self.stepped = true;
                if matches!(placement, phobic_core::engine::Placement::Split | phobic_core::engine::Placement::Cpu | phobic_core::engine::Placement::Experts) && !external {
                    self.say(Line::of("  ", look.dim()).add(note.clone(), look.s(look.need)).wrap(self.width(), 2));
                }
            }
            // a turn reports this itself; otherwise nobody would
            EngineState::Failed { error } if !self.busy() => self.error(&anyhow::anyhow!("{error}")),
            _ => {}
        }
        self.engine = e;
    }

    pub fn took(&mut self, text: &str) {
        self.flow.took(text, self.start.elapsed());
        self.eye.push(text);
    }

    /// More of the answer: its finished lines are printed, the last one stays in the live area.
    fn grow(&mut self, text: &str) {
        let (w, look) = (self.width(), self.look);
        let Some(s) = &mut self.stream else { return };
        s.all.push_str(text);
        s.tail.push_str(text);
        s.fresh.push_back((Instant::now(), text.chars().count()));
        let mut out = vec![];
        while let Some(i) = s.tail.find('\n') {
            let line: String = s.tail.drain(..=i).collect();
            out.extend(s.md.line(line.trim_end_matches(['\r', '\n']), w, &look));
        }
        self.say(out);
    }
    fn end_stream(&mut self) {
        let (w, look) = (self.width(), self.look);
        let Some(mut s) = self.stream.take() else { return };
        let mut out = vec![];
        if !s.tail.trim().is_empty() {
            out.extend(s.md.line(&s.tail, w, &look));
        }
        out.extend(s.md.finish(w, &look));
        out.push(Line::new());
        self.last_answer = s.all.trim().to_string();
        self.say(out);
    }

    fn item(&mut self, item: Item) {
        let (w, look) = (self.width(), self.look);
        match &item.body {
            ItemBody::User { text, .. } => {
                self.end_stream();
                (self.began, self.words) = (Instant::now(), 0);
                self.eye.push(text);
                self.say(view::user(text, w, &look));
            }
            ItemBody::Assistant { text } => {
                self.draft = None;
                match &self.stream {
                    Some(s) if s.id == item.id => self.end_stream(),
                    _ => {
                        self.end_stream();
                        self.stream = Some(Stream { id: item.id, md: Markdown::default(), tail: String::new(), all: String::new(), fresh: VecDeque::new() });
                        if std::mem::take(&mut self.stepped) {
                            self.say(vec![Line::new()]);
                        }
                        let t = text.clone();
                        self.took(&t);
                        self.words += t.split_whitespace().count();
                        self.grow(&t);
                    }
                }
            }
            ItemBody::Thinking { text, ms } => match self.thinking {
                Some((id, _)) if id == item.id => {
                    self.thinking = None;
                    self.say(vec![Line::of(format!("· thought for {}", view::seconds(*ms)), look.dim().italic())]);
                }
                _ => self.thinking = Some((item.id, text.split_whitespace().count())),
            },
            body @ (ItemBody::Tool { .. } | ItemBody::Check { .. }) => {
                let (state, name, target, output, changes) = match body {
                    ItemBody::Tool { state, name, target, output, changes, .. } => (*state, name.as_str(), target, output, changes.clone()),
                    ItemBody::Check { state, command, output, .. } => (*state, "run_command", command, output, vec![]),
                    _ => unreachable!(),
                };
                let sign = match name { "run_command" => ":!", "write_file" => ":w ", "edit_file" => ":s ", "search" => "/", "list_dir" => ":Ex ", _ => ":e " };
                self.echo = format!("{sign}{}", view::flat(target, 60));
                if matches!(state, ToolState::Running | ToolState::Waiting) {
                    if self.tool.as_ref().is_none_or(|t| t.id != item.id) {
                        self.end_stream();
                        self.output.clear();
                    }
                    (self.draft, self.tool) = (None, Some(item));
                    return;
                }
                (self.tool, self.stepped) = (None, true);
                let mut out = view::step(body, w, &look);
                let full = if output.trim().is_empty() { std::mem::take(&mut self.output) } else { output.clone() };
                if name == "run_command" && output.trim().is_empty() && !full.trim().is_empty() {
                    out.extend(view::tail(&full, 4, w, &look));
                }
                if !full.trim().is_empty() {
                    self.last_output = Some((target.clone(), full));
                }
                if let (false, Some(hub)) = (changes.is_empty(), self.hub.clone()) {
                    // reading two versions of a file from the history takes a moment, and belongs right here
                    let d = tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(hub.diff(&item.session, &changes)));
                    if let Ok(d) = d {
                        out.extend(view::diff(&d, 14, w, &look));
                    }
                }
                self.say(out);
            }
            ItemBody::Notice { level, text, offer } => {
                self.end_stream();
                self.say(view::notice(*level, text, *offer, w, &look));
            }
            ItemBody::End { ms, steps, tokens_read, tokens_written, tokens_per_s, files, stopped } => {
                self.end_stream();
                if *tokens_per_s > 0.0 {
                    self.speed = *tokens_per_s;
                }
                if std::mem::take(&mut self.stepped) {
                    self.say(vec![Line::new()]);
                }
                self.say(view::end(*ms, *steps, *tokens_read, *tokens_written, *tokens_per_s, *files, *stopped, w, &look));
            }
        }
    }

    // ---------------------------------------------------------------- keys

    fn keys(&mut self, batch: Vec<Event>) {
        let pressed = |e: &Event| matches!(e, Event::Key(k) if k.kind != KeyEventKind::Release);
        let letters = batch.iter().filter(|e| pressed(e) && matches!(e, Event::Key(KeyEvent { code: KeyCode::Char(_) | KeyCode::Enter | KeyCode::Tab, modifiers, .. }) if !modifiers.contains(KeyModifiers::CONTROL))).count();
        let last = batch.iter().rposition(pressed);
        let enter = batch.iter().enumerate().any(|(i, e)| pressed(e) && Some(i) != last && matches!(e, Event::Key(KeyEvent { code: KeyCode::Enter, .. })));
        // a burst with a line break inside was pasted: it goes into the text, and sends nothing
        if letters > 3 && (enter || letters > 40) && self.typing() {
            let text: String = batch
                .iter()
                .filter(|e| pressed(e))
                .filter_map(|e| match e {
                    Event::Key(KeyEvent { code: KeyCode::Char(c), .. }) => Some(*c),
                    Event::Key(KeyEvent { code: KeyCode::Enter, .. }) => Some('\n'),
                    Event::Key(KeyEvent { code: KeyCode::Tab, .. }) => Some('\t'),
                    _ => None,
                })
                .collect();
            return self.paste(&text);
        }
        for e in batch {
            match e {
                Event::Key(k) if k.kind != KeyEventKind::Release => self.key(k),
                Event::Paste(t) => self.paste(&t),
                Event::Resize(..) => {
                    self.again();
                    self.dress();
                }
                Event::FocusGained => self.focused = true,
                Event::FocusLost => self.focused = false,
                _ => {}
            }
        }
    }
    /// Draws the window again.
    fn again(&mut self) {
        if let Ok(mut lines) = self.screen.resized() {
            // only as many as fit, or they would be in your scrollback twice
            let room = self.screen.height.saturating_sub(self.live().0.len() + 1);
            let wide = self.screen.room();
            let (mut rows, mut from) = (0, lines.len());
            while from > 0 && rows + lines[from - 1].wrap(wide, 0).len() <= room {
                from -= 1;
                rows += lines[from].wrap(wide, 0).len();
            }
            lines.drain(..from);
            lines.append(&mut self.above);
            self.above = lines;
        }
        self.dirty = true;
    }
    fn typing(&self) -> bool {
        self.asks.is_empty() && self.menu.is_none() && self.form.is_none()
    }
    fn paste(&mut self, text: &str) {
        let now = self.now();
        self.mind.typed(now);
        self.end_intro();
        let text = text.trim_end_matches(['\r', '\n']);
        if let Some(f) = &mut self.form {
            f.text.insert(&text.replace(['\r', '\n'], " "));
        } else if self.typing() {
            self.input.insert(text);
            self.changed();
        }
    }

    fn end_intro(&mut self) {
        if self.intro.take().is_some() {
            let b = self.banner();
            self.say(b);
        }
    }

    fn key(&mut self, k: KeyEvent) {
        let now = self.now();
        self.mind.typed(now);
        self.end_intro();
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && k.code == KeyCode::Char('l') {
            return self.again();
        }
        if !self.asks.is_empty() {
            return self.ask_key(k);
        }
        if self.form.is_some() {
            return self.form_key(k);
        }
        if self.menu.is_some() {
            return self.menu_key(k);
        }
        if self.reader.is_some() && matches!(k.code, KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')) {
            self.reader = None;
            self.mind.along = false;
            return;
        }
        let armed = |a: &App, c: KeyCode| a.armed.is_some_and(|(k, t)| k == c && t.elapsed() < Duration::from_millis(1500));
        let line_break = k.code == KeyCode::Enter && (k.modifiers.intersects(KeyModifiers::SHIFT | KeyModifiers::ALT) || self.input.before().ends_with('\\') && self.input.at_end());
        match k.code {
            KeyCode::Char('c') if ctrl => {
                if self.busy() {
                    self.halt();
                } else if !self.input.is_empty() {
                    self.input.set("");
                    self.changed();
                } else if armed(self, KeyCode::Char('c')) {
                    self.done = true;
                } else {
                    self.armed = Some((KeyCode::Char('c'), Instant::now()));
                    self.toast("Ctrl+C again leaves.");
                }
            }
            KeyCode::Char('d') if ctrl && self.input.is_empty() => self.done = true,
            KeyCode::Char('o') if ctrl => act::whole_output(self),
            KeyCode::Char('t') if ctrl => act::theme(self, ""),
            KeyCode::Esc if !self.hints.is_empty() => self.hints.clear(),
            KeyCode::Esc if self.busy() => self.halt(),
            KeyCode::Esc if self.job.is_some() => {
                if armed(self, KeyCode::Esc) {
                    act::cancel(self);
                } else {
                    self.armed = Some((KeyCode::Esc, Instant::now()));
                    let t = self.job.as_ref().map(|j| j.title.clone()).unwrap_or_default();
                    self.toast(format!("Esc again cancels: {t}"));
                }
            }
            KeyCode::Esc if !self.input.is_empty() => {
                self.input.set("");
                self.changed();
            }
            KeyCode::Esc => {
                if armed(self, KeyCode::Esc) && self.session.is_some() {
                    self.armed = None;
                    act::rewind(self);
                } else {
                    self.armed = Some((KeyCode::Esc, Instant::now()));
                }
            }
            KeyCode::BackTab => {
                let next = match self.permission { Permission::Auto => Permission::Ask, Permission::Ask => Permission::Plan, Permission::Plan => Permission::Auto };
                act::set_permission(self, next);
            }
            KeyCode::Up | KeyCode::Down if !self.hints.is_empty() => {
                let n = self.hints.len();
                self.hint = (self.hint + if k.code == KeyCode::Up { n - 1 } else { 1 }) % n;
            }
            KeyCode::Tab if !self.hints.is_empty() => self.complete(false),
            KeyCode::Tab => {}
            _ if line_break => {
                if self.input.before().ends_with('\\') {
                    self.input.key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE), 80);
                }
                self.input.insert("\n");
                self.changed();
            }
            KeyCode::Enter => {
                let typed = self.input.text();
                // Enter takes the marked command or file, unless it is already there
                if let Some(h) = self.hints.get(self.hint).cloned() {
                    if h.put.trim_end() != self.input.word() || !h.whole && !typed.contains(' ') && h.put.ends_with(' ') && h.name.contains('<') {
                        return self.complete(true);
                    }
                }
                self.hints.clear();
                let t = self.input.take();
                self.submit(t);
            }
            _ => {
                let w = self.screen.room().saturating_sub(6);
                match self.input.key(k, w) {
                    Did::Changed => self.changed(),
                    Did::Moved => self.hints.clear(),
                    Did::Nothing => {}
                }
            }
        }
    }

    fn halt(&mut self) {
        if let (Some(hub), Some(s)) = (self.hub.clone(), &self.session) {
            let id = s.meta.id.clone();
            self.toast("Stopping…");
            self.attempt(async move { hub.stop(&id).await }, |a, _| a.toast = None);
        }
    }

    /// The text changed: what could it become?
    fn changed(&mut self) {
        let (text, word) = (self.input.before(), self.input.word());
        self.hint = 0;
        self.hints = act::hints(self, &text);
        self.asked_files += 1;
        if let Some(part) = word.strip_prefix('@').filter(|_| ops::fit_for_work(&self.dir).is_ok()) {
            let (n, part) = (self.asked_files, part.to_string());
            self.with_project(move |a, hub, p| {
                a.go(async move { hub.find_files(p.id, &part).await }, move |a, r| {
                    if a.asked_files == n {
                        a.hints = r.unwrap_or_default().into_iter().take(8).map(|f| Hint { put: format!("@{f} "), name: f, about: String::new(), whole: false }).collect();
                    }
                });
            });
        }
        if !text.starts_with('/') && text.trim().chars().count() > 2 {
            self.wake_model();
        }
    }
    fn complete(&mut self, run: bool) {
        let Some(h) = self.hints.get(self.hint).cloned() else { return };
        self.input.replace_word(&h.put);
        self.changed();
        if run && h.whole {
            self.hints.clear();
            let t = self.input.take();
            self.submit(t);
        }
    }

    /// A message or a command.
    pub fn submit(&mut self, text: String) {
        let t = text.trim().to_string();
        if t.is_empty() {
            return;
        }
        if let Some(rest) = t.strip_prefix('/') {
            let (word, args) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
            if let Some(c) = commands::find(word) {
                return act::run(self, c.name, word, args.trim());
            }
            // a path at the start of a message is no command
            if !word.is_empty() && !word.contains('/') && word.chars().all(|c| c.is_alphanumeric() || c == '-') {
                let near = commands::nearest(word).map(|c| format!(" Did you mean /{}?", c.name)).unwrap_or_default();
                return self.toast(format!("There is no command /{word}.{near} /help shows them all."));
            }
        }
        if !self.ready && self.held.is_some() {
            self.input.set(&t);
            let l = view::notice(phobic_core::store::Level::Warning, "No model is set up yet, so nobody can answer. /models shows what fits this computer and downloads one after you agree. Or connect an engine that is already running: /engine http://127.0.0.1:1234", None, self.width(), &self.look);
            return self.say(l);
        }
        if let Err(e) = ops::fit_for_work(&self.dir) {
            self.input.set(&t); // your words are not lost
            return self.error(&e);
        }
        let dir = self.dir.clone();
        let files: Vec<String> = t.split_whitespace().filter_map(|w| w.strip_prefix('@')).map(|w| w.trim_end_matches([',', '.', ';', ':', '?', '!', ')']).to_string()).filter(|f| !f.is_empty() && dir.join(f).is_file()).collect();
        self.reader = None;
        self.mind.along = false;
        self.with_session(move |a, hub, id| {
            a.attempt(async move { hub.send(&id, &t, files).await }, |_, _| {});
        });
    }

    // ---------------------------------------------------------------- questions of the guard

    /// What can be answered: the letter, the words, the answer
    pub fn answers(r: &ApprovalRequest) -> Vec<(char, String, Option<Answer>)> {
        let mut a = vec![('y', "Allow once".to_string(), Some(Answer::Once))];
        if let Some(s) = view::scope(r) {
            a.push(('s', format!("Allow {s}"), Some(Answer::Session)));
        }
        if let Some(h) = &r.host {
            a.push(('a', format!("Always allow {h}"), Some(Answer::Host)));
        }
        a.push(('n', "No, and say what to do instead".into(), None));
        a
    }

    fn ask_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let width = self.screen.room();
        let Some(q) = self.asks.front_mut() else { return };
        if ctrl && k.code == KeyCode::Char('c') {
            return self.halt();
        }
        if ctrl && k.code == KeyCode::Char('o') {
            let (r, look) = (q.request.clone(), self.look);
            let mut out = vec![Line::of(view::question(&r), look.s(look.need).bold())];
            out.extend(r.target.lines().flat_map(|l| Line::of(format!("  {l}"), look.text()).wrap(width, 2)));
            if let Some(d) = &r.diff {
                out.extend(view::diff(d, usize::MAX, width, &look));
            }
            return self.say(out);
        }
        // you were typing when it appeared: those keys were not meant as an answer
        if q.since.elapsed() < Duration::from_millis(700) {
            q.since = q.since.max(Instant::now() - Duration::from_millis(450));
            return;
        }
        let list = App::answers(&q.request);
        if let Some(note) = &mut q.note {
            match k.code {
                KeyCode::Esc => q.note = None,
                KeyCode::Enter => {
                    let t = note.text().trim().to_string();
                    self.answer(Answer::Deny { note: t });
                }
                _ => drop(note.key(k, width - 6)),
            }
            return;
        }
        match k.code {
            KeyCode::Up | KeyCode::BackTab => q.at = (q.at + list.len() - 1) % list.len(),
            KeyCode::Down | KeyCode::Tab => q.at = (q.at + 1) % list.len(),
            KeyCode::Esc => q.note = Some(Editor::default()),
            KeyCode::Enter => self.choose(q_at(&self.asks)),
            KeyCode::Char(c) if !ctrl => {
                if let Some(i) = list.iter().position(|(l, _, _)| *l == c.to_ascii_lowercase()) {
                    self.choose(i);
                }
            }
            _ => {}
        }
    }
    fn choose(&mut self, i: usize) {
        let Some(q) = self.asks.front_mut() else { return };
        match App::answers(&q.request).into_iter().nth(i) {
            Some((_, _, Some(a))) => self.answer(a),
            Some(_) => {
                (q.at, q.note) = (i, Some(Editor::default()));
            }
            None => {}
        }
    }
    fn answer(&mut self, a: Answer) {
        let Some(q) = self.asks.pop_front() else { return };
        let look = self.look;
        let what = if q.request.layer == "network" { format!("connect to {}", q.request.target) } else { format!("{} {}", view::verb(&q.request.action).0, view::flat(&q.request.target, 200)) };
        let (word, c) = match &a {
            Answer::Once => ("you allowed".to_string(), look.ok),
            Answer::Session => (format!("you allowed {}:", view::scope(&q.request).unwrap_or_default()), look.ok),
            Answer::Host => (format!("you always allow {}:", q.request.host.clone().unwrap_or_default()), look.ok),
            Answer::Deny { .. } => ("you said no to".to_string(), look.bad),
        };
        let mut lines = vec![Line::of("? ", look.s(c).bold()).add(format!("{word} "), look.s(c)).add(what, look.quiet()).cut(self.width())];
        if let Answer::Deny { note } = &a {
            if !note.is_empty() {
                lines.push(Line::of(format!("  “{note}”"), look.quiet()).cut(self.width()));
            }
        }
        self.say(lines);
        if let Some(h) = &self.hub {
            h.answer(q.request.id, a);
        }
        if let Some(next) = self.asks.front_mut() {
            next.since = Instant::now();
        }
    }

    // ---------------------------------------------------------------- pictures

    fn draw(&mut self) -> Result<()> {
        let now = Instant::now();
        let t = self.now();
        let dt = now.duration_since(self.drawn).as_secs_f64().min(0.25) * 1000.0;
        if self.intro.is_some_and(|i| i.elapsed() > super::draw::INTRO) {
            self.end_intro();
        }
        self.toast.take_if(|(_, since)| since.elapsed() > Duration::from_secs(5));
        self.zap.take_if(|since| since.elapsed() > super::draw::ZAP);
        let eye = self.settings.effects.eye;
        self.mind.job = self.job.as_ref().map(|j| (if j.bytes { Mood::Fetching } else if j.total == 0 { Mood::Probing } else { Mood::Operating }, if j.total > 0 { j.done as f32 / j.total as f32 } else { 0.0 }));
        self.mind.turn(self.stance(), t);
        let wait = if eye || self.settings.effects.line {
            let (caret, pen, middle, wide) = (self.caret, self.pen, self.eye.cols as f32 / 2.0 + 1.0, self.width() as f32 * 0.42);
            let track = self.settings.effects.track;
            let at = move |col: f32| ((col - middle) / wide).clamp(-1.0, 1.0);
            self.mind.tick(t, dt, move |g| {
                use super::mind::Gaze;
                match g {
                    Gaze::Caret => Some((at(caret), 0.85)),
                    Gaze::Tail | Gaze::Words if track => Some((at(pen), -0.8)),
                    Gaze::Step if track => Some((at(middle + wide * 0.5), -0.7)),
                    _ => None,
                }
            })
        } else {
            f64::INFINITY
        };
        // what it is made of rises while something really comes in
        if self.settings.effects.rise && self.moves() && eye && (self.eye.waiting() || self.busy() || self.job.is_some()) && self.drawn.elapsed() > Duration::from_millis(20) {
            self.eye.rise();
        }
        self.flow.slide(self.start.elapsed());
        let (live, cursor) = self.live();
        let above = std::mem::take(&mut self.above);
        let (tone, ink, back, light) = (self.tone(), self.look.ink, self.look.back, self.look.light);
        let picture = self.hang.take().and_then(|h| {
            let eye = if h.big { &mut self.big.as_mut()?.1 } else { &mut self.eye };
            let (rows, cols, f) = (eye.rows, eye.cols, eye.fine.as_mut()?);
            // what you type shows at once, but the eye needn't be painted anew for every key, and less often beside an answer
            if f.sixel.is_empty() || self.painted.elapsed() >= if self.state == RunState::Idle { FRAME * 3 / 2 } else { FRAME * 3 } {
                let rgb = |i: super::style::Ink, or| if let super::style::Ink::Rgb(r, g, b) = i { [r, g, b] } else { or };
                f.draw(&h.pose, rgb(tone, [214; 3]), rgb(ink, if light { [40; 3] } else { [214; 3] }), back, light);
                self.painted = Instant::now();
            }
            Some(super::screen::Picture { row: h.row, col: h.col, rows, cols, id: f.id << 1 | h.big as u64, sixel: &f.sixel })
        });
        self.screen.frame(&above, live, cursor, picture)?;
        (self.drawn, self.dirty) = (Instant::now(), false);

        // when is the next picture worth it?
        let still = !self.moves();
        let mut next = if wait <= 0.0 { if self.eye.fine.is_some() && !self.busy() { 50.0 } else { 80.0 } } else { wait.max(if still { 500.0 } else { 60.0 }) };
        if !eye {
            next = next.max(1000.0);
        }
        if self.intro.is_some() || self.zap.is_some() {
            next = 40.0;
        }
        if self.reader.is_some() {
            next = f64::min(next, 60.0);
        }
        if self.stream.as_ref().is_some_and(|s| !s.fresh.is_empty()) && self.settings.effects.reveal && !still {
            next = f64::min(next, 60.0);
        }
        if self.busy() || self.job.is_some() {
            next = f64::min(next, if still { 1000.0 } else { 160.0 });
        }
        if !self.flow.quiet() {
            next = f64::min(next, 200.0);
        }
        if self.toast.is_some() {
            next = f64::min(next, 1000.0);
        }
        self.wake = next.is_finite().then(|| self.drawn + Duration::from_secs_f64(next / 1000.0));
        if self.taskbar {
            if let Some(j) = self.job.as_ref().filter(|j| j.total > 0) {
                let s = format!("\x1b]9;4;1;{}\x07", j.done * 100 / j.total);
                self.screen.signal(&s);
            }
        }
        Ok(())
    }

    pub fn clear_taskbar(&mut self) {
        if self.taskbar {
            self.screen.signal("\x1b]9;4;0\x07");
        }
    }
    pub fn quit(&mut self) {
        self.done = true;
    }

    async fn leave(&mut self) {
        if let Some(j) = self.job.take() {
            j.stop.abort();
            self.clear_taskbar();
        }
        let resume = self.session.as_ref().filter(|s| s.meta.turns > 0).map(|s| s.meta.title.clone());
        let above = std::mem::take(&mut self.above);
        let _ = self.screen.frame(&above, vec![], None, None);
        self.screen.close();
        if let Some(title) = resume {
            println!("{} -c   continues “{}”", crate::brand::COMMAND, view::flat(&title, 60));
        }
        if let Some(h) = self.hub.take() {
            // a running turn is saved, and the GPU is freed
            let _ = tokio::time::timeout(Duration::from_secs(5), h.shut_down()).await;
        }
    }
}

fn q_at(asks: &VecDeque<Asking>) -> usize {
    asks.front().map(|q| q.at).unwrap_or(0)
}
