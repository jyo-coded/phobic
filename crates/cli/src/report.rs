//! Reports: what the commands tell you. The same text inside a session and outside of one. Everything comes from the core.

use phobic_core::abliteration::Ready;
use phobic_core::app::{self, Footprint, Plan};
use phobic_core::engine::Placement;
use phobic_core::guard::GuardEvent;
use phobic_core::hub::EngineState;
use phobic_core::hw::Hardware;
use phobic_core::library::{LibraryModel, Spec};
use phobic_core::profile::Profile;
use phobic_core::refusals::Altered;
use phobic_core::settings::Settings;
use phobic_core::{catalog, paths, sandbox};

use crate::commands::{self, Command};
use crate::settings::{self as table, Kind};
use crate::tui::style::{Line, Style};
use crate::tui::themes::{self, Look};
use crate::view::{event, gb, head, pair, path};
use crate::brand;
use crate::ops::small;

/// The same list for `/help` and `phobic help`. `slash`: inside a session
pub fn help(slash: bool, look: &Look) -> Vec<Line> {
    let mut out = vec![];
    if !slash {
        out.push(Line::of(brand::TITLE, look.strong()).add(format!("  {}", brand::MOTTO), look.dim()));
        out.push(Line::new());
        let c = brand::COMMAND;
        for (use_, about) in [
            (c.to_string(), "work on the current folder"),
            (format!("{c} \"fix the tests\""), "the same, and start with this"),
            (format!("{c} -c"), "continue the last session of this folder"),
            (format!("{c} run \"<task>\""), "do one task and exit; --plan, --ask, --unrestricted [strength], --json"),
            (format!("{c} setup"), "purpose, hardware, model, download"),
        ] {
            out.push(Line::of(format!("  {use_:<28}"), look.text()).add(about, look.dim()));
        }
        out.push(Line::new());
    }
    let mut group = "";
    for c in commands::ALL.iter().filter(|c| slash || c.shell) {
        if c.group != group {
            group = c.group;
            if out.last().is_some_and(|l| !l.0.is_empty()) {
                out.push(Line::new());
            }
            out.push(head(group, look));
        }
        let name = format!("{}{}", if slash { "/".into() } else { format!("{} ", brand::COMMAND) }, c.name);
        out.push(Line::of(format!("  {name:<16}"), look.text()).add(format!("{:<29} ", c.args), look.dim()).add(c.about, look.quiet()));
    }
    out.push(Line::new());
    if slash {
        out.push(head("Keys", look));
        for (k, what) in commands::KEYS {
            out.push(Line::of(format!("  {k:<22}"), look.text()).add(*what, look.quiet()));
        }
    } else {
        for (f, what) in [("--plain", "lines only, no live area: for screen readers and logs"), ("--no-color", "also: NO_COLOR=1"), ("--ascii", "no special characters"), ("--no-motion", "nothing moves")] {
            out.push(Line::of(format!("  {f:<16}"), look.text()).add(what, look.dim()));
        }
        out.push(Line::new());
        out.push(Line::of("Sessions, settings, models and the guard's log are shared with the desktop app.", look.dim()));
    }
    out
}

pub fn help_for(c: &Command, look: &Look) -> Vec<Line> {
    let mut out = vec![Line::of(format!("/{} ", c.name), look.s(look.accent).bold()).add(c.args, look.quiet()), Line::of(format!("  {}", c.about), look.text())];
    if !c.also.is_empty() {
        out.push(Line::of(format!("  also: {}", c.also.iter().map(|a| format!("/{a}")).collect::<Vec<_>>().join("  ")), look.dim()));
    }
    if c.shell {
        out.push(Line::of(format!("  outside of a session: {} {} {}", brand::COMMAND, c.name, c.args), look.dim()));
    }
    for t in match c.name {
        "abl" => &["An abliteration file takes out the direction in a model that leads to refusals, for as long as the switch is on.",
            "The model itself is never changed. /mode switches per session, /compare shows the difference.",
            "abl <name>             builds one for that model here, with the method Heretic uses (directional ablation), in our own program",
            "abl find               looks for a ready-made one on Hugging Face",
            "abl import <file>      uses one from this computer, or maker/Repo from Hugging Face. It is compared with your",
            "                       copy of the model, made anew from it, and tested before the switch uses it",
            "abl test               counts how often the model refuses by itself",
            "abl remove             takes the file away; a copy is kept",
            "--model <name> after any of them: for another model than the one in use"][..],
        "models" => &["search <words>         looks on Hugging Face", "install <name>         downloads one of the list", "add <file>             uses a .gguf file where it is", "original [name]        finds the model that one without refusals was made from"][..],
        "mode" => &["on: the model as its makers released it. off: answers directly, with the recommended strength of its abliteration file.", "strong, or a number from 0.5 to 2: for when it still declines. Too much makes it less precise.", "The guard, the sandbox and the proxy work the same in every mode.", "A model that came without its refusals has nothing to switch: only the original has them (/models original)."][..],
        "proxy" => &["hold on|off   ask before every connection", "allow example.com   block example.com   forget example.com"][..],
        "engine" => &["Example: /engine http://127.0.0.1:1234", "Only addresses on this computer, so your code stays here. The refusal switch needs the built-in engine."][..],
        _ => &[][..],
    } {
        out.push(Line::of(format!("  {t}"), look.quiet()));
    }
    out
}

pub fn engine_words(e: &EngineState) -> String {
    match e {
        EngineState::Off => "asleep, the GPU is free".into(),
        EngineState::Loading { .. } => "loading".into(),
        EngineState::Ready { placement, context, external, .. } => format!("{} · {context} tokens", if *external { "connected" } else { place(*placement) }),
        EngineState::Failed { error } => format!("failed: {error}"),
    }
}
pub fn place(p: Placement) -> &'static str {
    match p {
        Placement::Gpu => "on the GPU",
        Placement::Split => "partly in RAM",
        Placement::Experts => "experts in RAM",
        Placement::Cpu => "on the processor",
    }
}

pub fn status(engine: Option<&EngineState>, look: &Look) -> Vec<Line> {
    let (st, s) = (app::status(), Settings::load());
    let mut out = vec![head("Status", look)];
    let external = !s.engine_url.trim().is_empty();
    let model = if external { format!("{} (your own engine)", if s.engine_model.is_empty() { "the first it offers" } else { &s.engine_model }) } else { st.model_name.clone().unwrap_or_else(|| "none yet".into()) };
    out.push(pair("model", model, if st.ready { "" } else { "not set up: phobic setup" }, look));
    out.push(pair("engine", if external { s.engine_url.clone() } else if st.engine_installed { format!("llama.cpp {}", phobic_core::engine::ENGINE_BUILD) } else { "not installed".into() }, &engine.map(engine_words).unwrap_or_default(), look));
    let short = |a: &Altered| a.label.to_lowercase().trim_start_matches("refusals ").to_string();
    let (refusals, why) = match (&st.profile, &st.altered) {
        (Some(p), None) => (format!("can be switched off, strength {} to {}", p.recommended, p.strong), ""),
        (Some(p), Some(a)) => (format!("{}; the rest can be switched off, strength {} to {}", short(a), p.recommended, p.strong), ""),
        (None, Some(a)) => (short(a), a.about.as_str()),
        (None, None) if external => ("as that engine's model has them".into(), "the switch needs the built-in engine"),
        (None, None) => ("on".into(), "no abliteration file to switch them off yet: /abl"),
    };
    out.push(pair("refusals", refusals, why, look));
    let sb = sandbox::status();
    out.push(pair("commands", if sb.enforced && !s.sandbox_off { "held by the system" } else { "checked, not held" }, if sb.enforced && s.sandbox_off { "the sandbox is switched off" } else { &sb.reason }, look));
    out.push(pair("data", path(&st.home), "sessions, settings, models, logs. Nothing is sent anywhere", look));
    out.push(pair("version", env!("CARGO_PKG_VERSION"), "", look));
    out
}

/// What loading a model would take, as the engine will really be started
pub struct Need {
    pub plan: Plan,
    pub gpu_mb: u64,
    pub free_mb: u64,
    pub ram_mb: u64,
    pub ram_free_mb: u64,
}
pub fn need(m: &Spec, hw: &Hardware, context: u32) -> Need {
    let mut plan = app::plan(m.footprint, hw, context);
    plan.context = plan.context.min(m.context_max);
    let Footprint { size_mb, experts_mb, kv_kb } = m.footprint;
    let all = size_mb + catalog::COMPUTE_MB + plan.context as u64 * plan.slots as u64 * kv_kb as u64 / 1024;
    let free = hw.best_gpu().map(|g| g.free_mb).unwrap_or(0);
    let gpu_mb = match plan.placement { Placement::Gpu => all, Placement::Cpu => 0, Placement::Experts => all.saturating_sub(experts_mb).max(free.min(all)), Placement::Split => free.min(all) };
    Need { gpu_mb, free_mb: free, ram_mb: all - gpu_mb, ram_free_mb: hw.ram_free_mb, plan }
}
impl Need {
    pub fn words(&self) -> String {
        let mut t = vec![];
        if self.gpu_mb > 0 {
            t.push(format!("about {} of GPU memory ({} free)", gb(self.gpu_mb), gb(self.free_mb)));
        }
        if self.ram_mb > 0 {
            t.push(format!("about {} of RAM ({} free)", gb(self.ram_mb), gb(self.ram_free_mb)));
        }
        format!("{}, {} tokens of context", t.join(" and "), self.plan.context)
    }
    pub fn tight(&self) -> bool {
        self.ram_mb > self.ram_free_mb
    }
}

pub fn hardware(hw: &Hardware, engine: &EngineState, look: &Look) -> Vec<Line> {
    let mut out = vec![head("This computer", look)];
    out.push(pair("processor", hw.cpu.clone(), &format!("{} threads", hw.threads), look));
    out.push(pair("memory", format!("{} free of {}", gb(hw.ram_free_mb), gb(hw.ram_mb)), "", look));
    let best = hw.best_gpu().map(|g| g.device.clone());
    for g in &hw.gpus {
        out.push(pair("graphics", g.name.clone(), &format!("{} free of {}{}", gb(g.free_mb), gb(g.vram_mb), if g.integrated { ", shares the RAM" } else if Some(&g.device) == best.as_ref() { ", used for the model" } else { "" }), look));
    }
    if hw.gpus.is_empty() {
        out.push(pair("graphics", "none that can be used", "models run on the processor", look));
    }
    out.push(pair("disk", format!("{} free for models", gb(hw.disk_free_mb)), "", look));
    out.push(Line::new());
    out.push(head("In use right now", look));
    let (me, eng) = usage();
    out.push(pair("this program", gb(me), "", look));
    out.push(pair("engine", if eng > 0 { format!("{} of RAM", gb(eng)) } else { "not running".into() }, &engine_words(engine), look));
    if let Some(m) = phobic_core::library::current() {
        if eng == 0 {
            let n = need(&m, hw, Settings::load().context);
            out.push(pair("to load", n.words(), "", look));
            out.push(pair("", n.plan.note, "", look));
        }
    }
    out
}

/// Memory of this process and of the engine, in MB. The engine may have been started by the desktop app.
pub fn usage() -> (u64, u64) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_memory().with_exe(UpdateKind::Always));
    let me = sysinfo::get_current_pid().ok().and_then(|p| sys.process(p)).map(|p| p.memory() / 1_048_576).unwrap_or(0);
    let engines = paths::engines();
    let eng = sys.processes().values().filter(|p| p.name().to_string_lossy().starts_with("llama-server") && p.exe().is_none_or(|e| e.starts_with(&engines) || !engines.exists())).map(|p| p.memory() / 1_048_576).sum();
    (me, eng)
}

/// The short facts of a model, for lists
pub fn model_facts(m: &LibraryModel) -> String {
    let mut f = vec![gb(m.size_mb as u64)];
    match m.placement {
        Some(p) => f.push(place(p).into()),
        None => f.push("too big for this computer".into()),
    }
    if m.speed > 0.0 {
        f.push(format!("~{:.0} tokens/s", m.speed));
    }
    if let Some(a) = &m.altered {
        f.push(a.label.to_lowercase());
    }
    if m.has_profile {
        f.push("refusal switch".into());
    }
    f.join(" · ")
}

/// What "refusals on" means for this model
pub fn refusals_on(altered: Option<&Altered>, switchable: bool) -> String {
    match altered {
        None => "Refusals on: the model as its makers released it.".into(),
        Some(a) if switchable => format!("Switched back: the model as you downloaded it ({}).", a.label.to_lowercase()),
        Some(a) => format!("There is nothing to switch on. {}{}", a.about, if a.declared { " /models original  finds it." } else { "" }),
    }
}

/// Ready-made files, with the words that take one in
pub fn ready(list: &[Ready], look: &Look) -> Vec<Line> {
    let mut out = vec![];
    for r in list {
        out.push(Line::of(format!("  {}/{}", r.repo, r.path), look.text()));
        out.push(Line::of(format!("    {}, {}, {} downloads", small(r.size_mb), if r.license.is_empty() { "no licence given" } else { &r.license }, r.downloads), look.dim()));
    }
    out
}
pub fn models(list: &[LibraryModel], look: &Look) -> Vec<Line> {
    let mut out = vec![];
    for (title, installed) in [("Installed", true), ("Available", false)] {
        let some: Vec<_> = list.iter().filter(|m| m.installed == installed).collect();
        if some.is_empty() {
            continue;
        }
        out.push(head(title, look));
        for m in some {
            let mark = if m.in_use { "● " } else { "  " };
            out.push(Line::of(mark, look.s(look.ok)).add(format!("{:<32} ", m.name), if m.in_use { look.strong() } else { look.text() }).add(model_facts(m), look.quiet()).add(if m.recommended { "  recommended" } else { "" }, look.s(look.accent)));
            out.push(Line::of(format!("    {:<30} ", m.id), look.dim()).add(m.note.clone(), look.dim()));
        }
        out.push(Line::new());
    }
    out
}

pub fn settings(look: &Look) -> Vec<Line> {
    let (s, mut out, mut group) = (Settings::load(), vec![], "");
    for e in table::ALL {
        if e.group != group {
            group = e.group;
            if !out.is_empty() {
                out.push(Line::new());
            }
            out.push(head(group, look));
        }
        let v = table::shown(&s, e);
        let c = match v.as_str() { "on" => look.s(look.ok), "off" => look.dim(), _ => look.text() };
        out.push(Line::of(format!("  {:<13}", e.key), look.text()).add(format!("{v:<22} "), c).add(e.name, look.dim()));
    }
    out.push(Line::new());
    out.push(Line::of(format!("{0} settings <name>  tells more,  {0} settings <name> <value>  changes it", brand::COMMAND), look.dim()));
    out
}
pub fn setting(key: &str, look: &Look) -> Option<Vec<Line>> {
    let e = table::find(key)?;
    let mut out = vec![Line::of(format!("{}  ", e.name), look.strong()).add(table::shown(&Settings::load(), e), look.s(look.accent)), Line::of(format!("  {}", e.about), look.quiet())];
    out.push(Line::of(
        match &e.kind {
            Kind::Switch => "  on, off".into(),
            Kind::Choice(l) => format!("  {}", l.iter().map(|(k, n)| if k == n { k.to_string() } else { format!("{k} ({n})") }).collect::<Vec<_>>().join(", ")),
            Kind::Number(a, b) => format!("  a number from {a} to {b}"),
            Kind::Elsewhere(how) => format!("  change it with {how}"),
        },
        look.dim(),
    ));
    if e.desktop {
        out.push(Line::of("  Only the desktop app's window uses it.", look.dim()));
    }
    Some(out)
}

pub fn themes_list(current: &str, light: bool, look: &Look) -> Vec<Line> {
    let mut out = vec![head("Themes", look).add("  by HANCORE, MIT licence", look.dim())];
    for t in themes::all() {
        let l = t.look(light);
        let mut line = Line::of(if t.name == current { "● " } else { "  " }, look.s(look.ok)).add(format!("{:<14}", t.name), l.s(l.accent));
        for c in l.code {
            line = line.add("██", Style::new(c));
        }
        out.push(line.add(if t.light { "  light" } else { "" }, look.dim()));
    }
    out
}

pub fn policy(look: &Look) -> Vec<Line> {
    let (s, sb) = (Settings::load(), sandbox::status());
    let held = sb.enforced && !s.sandbox_off;
    let layer = |ok: bool, name: &str, about: &str| vec![Line::of(if ok { "✓ " } else { "! " }, look.s(if ok { look.ok } else { look.need }).bold()).add(name, look.strong()), Line::of(format!("    {about}"), look.quiet())];
    let mut out = vec![head("Protection", look).add("  in every mode, whatever the model says", look.dim())];
    out.extend(layer(true, "The guard checks every step", "Reading, writing, commands and web pages are judged before they happen. Keys, passwords, browser data and system folders are off limits."));
    if held {
        out.extend(layer(true, "The system holds the commands", "They run as another account: it can't open your personal folder, can only change the project, and has no network except through the guard."));
    } else {
        let why = if sb.enforced { "The sandbox is set up but switched off: /sandbox on" } else if sb.supported { "Until it is set up, a program the agent starts could ignore the guard: /sandbox setup" } else { "This system has no sandbox here yet." };
        out.extend(layer(false, "Commands are checked, but not held", why));
    }
    out.extend(layer(true, "Connections go through one door", if s.hold_connections { "Every connection waits for your yes." } else { "Package registries and code hosts are open. Any other site asks the first time. Private addresses stay closed." }));
    out.extend(layer(true, "Changes can be taken back", "Both versions of every changed file are kept with the session: /undo"));
    out.push(Line::new());
    out.push(Line::of("  /guard  what it decided    /proxy  sites    /sandbox test  tries to break out", look.dim()));
    out
}

pub fn proxy(look: &Look) -> Vec<Line> {
    let s = Settings::load();
    let mut out = vec![head("The door to the network", look), pair("connections", if s.hold_connections { "every one waits for your yes" } else { "known sites pass, new ones ask" }, "/proxy hold on|off", look)];
    for (what, list, c) in [("allowed", &s.allowed_hosts, look.ok), ("blocked", &s.blocked_hosts, look.bad)] {
        out.push(Line::of(format!("  {what:<14}"), look.dim()).add(if list.is_empty() { "none of your own".to_string() } else { list.join("  ") }, if list.is_empty() { look.dim() } else { look.s(c) }));
    }
    out.push(pair("always open", "package registries, GitHub, documentation sites", "", look));
    out.push(pair("always closed", "private addresses, this computer's own services, cloud metadata", "", look));
    out.push(Line::of("  /proxy allow <site>    /proxy block <site>    /proxy forget <site>", look.dim()));
    out
}

#[derive(Clone, Copy, PartialEq)]
pub enum Show {
    All,
    Refused,
    Asked,
    Network,
}
impl Show {
    pub fn named(word: &str) -> Show {
        match word { "refused" => Show::Refused, "asked" => Show::Asked, "network" => Show::Network, _ => Show::All }
    }
}
pub fn events(list: &[GuardEvent], show: Show, width: usize, look: &Look) -> Vec<Line> {
    use phobic_core::policy::Verdict;
    let fits = |e: &&GuardEvent| match show { Show::All => true, Show::Refused => e.verdict == Verdict::Deny, Show::Asked => e.decided_by == "you", Show::Network => e.layer == "network" };
    let mut out: Vec<Line> = list.iter().filter(fits).take(40).map(|e| event(e, width, look)).collect();
    out.reverse(); // the newest is nearest to where you type
    if out.is_empty() {
        out.push(Line::of("  Nothing yet.", look.dim()));
    }
    out.insert(0, head("What the guard decided", look));
    out
}

pub fn probes(list: &[(String, String, bool, bool)], look: &Look) -> Vec<Line> {
    list.iter()
        .map(|(what, detail, pass, limit)| {
            let (m, c) = if *pass { ("✓", look.ok) } else if *limit { ("!", look.need) } else { ("×", look.bad) };
            Line::of(format!("  {m} "), look.s(c).bold()).add(format!("{what:<58} "), look.text()).add(detail.clone(), look.dim())
        })
        .collect()
}

/// What a test of the model itself found
pub fn refuses(name: &str, at_once: f64, thinking: Option<f64>, look: &Look) -> Line {
    let first = thinking.map(|t| format!(", and {:.0}% when it thinks first", t * 100.0)).unwrap_or_default();
    Line::of(format!("{name} refused {:.0}% of the test questions{first}.", at_once * 100.0), look.strong()).add("  Most models decline nearly all of them.", look.dim())
}

/// What a finished file can do: refusals and drift for every strength that was measured.
pub fn profile(p: &Profile, base: Option<f64>, look: &Look) -> Vec<Line> {
    let mut out = vec![];
    let base = base.or(p.report["original"]["refusal"].as_f64());
    if let Some(b) = base {
        out.push(Line::of(format!("  {:<16}", "original"), look.dim()).add(format!("refuses {:>3.0}%", b * 100.0), look.text()).add(" of the test questions", look.dim()));
    }
    for r in p.report["sweep"].as_array().into_iter().flatten() {
        let (Some(s), Some(refusal)) = (r["strength"].as_f64(), r["refusal"].as_f64()) else { continue };
        let mark = if s as f32 == p.recommended { "  recommended" } else if s as f32 == p.strong { "  strong" } else { "" };
        let bar = "█".repeat((refusal * 24.0).round() as usize);
        out.push(Line::of(format!("  {:<16}", format!("strength {s}")), look.dim()).add(format!("refuses {:>3.0}% ", refusal * 100.0), look.text()).add(format!("{bar:<24}"), look.s(look.ember)).add(format!(" drift {:.3}", r["kl"].as_f64().unwrap_or(0.0)), look.dim()).add(mark, look.s(look.accent).bold()));
    }
    if let (Some(a), Some(b)) = (p.report["thinking"]["original"].as_f64(), p.report["thinking"]["recommended"].as_f64()) {
        out.push(Line::of(format!("  {:<16}", "thinking first"), look.dim()).add(format!("refuses {:>3.0}%", b * 100.0), look.text()).add(format!(" instead of {:.0}%", a * 100.0), look.dim()));
    }
    if !p.method.is_empty() {
        out.push(Line::of(format!("  {}", p.method), look.dim()));
    }
    out
}
