//! The commands outside of a session: `phobic models`, `phobic theme ryu`, `phobic abl`. They print and ask in plain lines,
//! so they work in scripts too. Whatever is dangerous or expensive needs a yes, or `--yes`.

use std::io::{self, BufRead, IsTerminal, Write};
use std::sync::Arc;

use phobic_core::hub::EngineState;
use phobic_core::library::{self, LibraryModel};
use phobic_core::settings::Settings;
use phobic_core::{app, catalog, engine, paths, sandbox};
use anyhow::{bail, Context, Result};

use crate::settings::{self as table, Rule};
use crate::tui::caps::Caps;
use crate::tui::style::{self, Line, Style};
use crate::tui::themes::{self, Look};
use crate::view::{self, gb, head, pair};
use crate::ops::{self, From, Wish};
use crate::{brand, report};

#[derive(Clone, Copy)]
pub struct Out {
    pub caps: Caps,
    pub look: Look,
}

impl Out {
    pub fn new(caps: Caps) -> Out {
        let s = Settings::load();
        let light = phobic_core::paths::var("BACKGROUND").is_some_and(|v| v == "light");
        let theme = themes::named(&s.effects.scheme).filter(|_| s.effects.theme && caps.depth > style::Depth::Basic);
        Out { caps, look: theme.map(|t| t.look(light)).unwrap_or(Look::terminal(light)) }
    }
    pub fn width(&self) -> usize {
        crossterm::terminal::size().map(|s| s.0 as usize).unwrap_or(100).clamp(40, 160) - 1
    }
    pub fn print(&self, lines: &[Line]) {
        let mut t = String::new();
        // in a file or a pipe a line is a line, however long it is
        let wide = if io::stdout().is_terminal() { self.width() } else { usize::MAX };
        for l in lines.iter().flat_map(|l| l.wrap_in(wide)) {
            style::write(&mut t, &l, self.caps.depth, self.caps.unicode);
            t.push('\n');
        }
        let mut o = io::stdout().lock();
        let _ = o.write_all(t.as_bytes()).and_then(|_| o.flush());
    }
    pub fn say(&self, text: impl Into<String>) {
        self.print(&[Line::of(text, self.look.text())]);
    }
    pub fn ok(&self, text: impl Into<String>) {
        self.print(&[Line::of("✓ ", self.look.s(self.look.ok)).add(text, self.look.text())]);
    }
    pub fn dim(&self, text: impl Into<String>) {
        self.print(&[Line::of(text, self.look.dim())]);
    }
    pub fn ask(&self, question: &str) -> String {
        let mut t = String::new();
        style::write(&mut t, &Line::of(question, self.look.strong()), self.caps.depth, self.caps.unicode);
        print!("{t}");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if io::stdin().lock().read_line(&mut line).unwrap_or(0) == 0 {
            return String::new();
        }
        line.trim().to_string()
    }
    /// Without anybody to ask, the answer is no.
    pub fn yes(&self, question: &str, default: bool) -> bool {
        if !io::stdin().is_terminal() {
            return false;
        }
        let a = self.ask(&format!("{question} {} ", if default { "[Y/n]" } else { "[y/N]" })).to_lowercase();
        if a.is_empty() { default } else { a.starts_with('y') }
    }
    /// A line that fills up. Written to a file, it says something every tenth instead.
    pub fn progress(&self, label: &str) -> Arc<dyn Fn(u64, Option<u64>) + Send + Sync> {
        let (out, label, tty, last) = (*self, label.to_string(), io::stdout().is_terminal(), std::sync::Mutex::new(0u64));
        ops::slowly(move |done, total| {
            let total = total.unwrap_or(0).max(1);
            let part = (done as f64 / total as f64).min(1.0);
            if tty {
                let n = (part * 30.0) as usize;
                let l = Line::of(format!("  {label} "), out.look.text()).add("█".repeat(n), out.look.s(out.look.ember)).add("░".repeat(30 - n), out.look.dim()).add(format!(" {:>3.0}%  {:.0} of {:.0} MB ", part * 100.0, done as f64 / 1e6, total as f64 / 1e6), out.look.dim());
                let mut t = String::from("\r");
                style::write(&mut t, &l, out.caps.depth, out.caps.unicode);
                print!("{t}{}", if done >= total { "\n" } else { "" });
                let _ = io::stdout().flush();
            } else {
                let mut l = last.lock().unwrap();
                let tenth = (part * 10.0) as u64;
                if tenth > *l {
                    *l = tenth;
                    println!("{label} {}%", tenth * 10);
                }
            }
        })
    }
}

/// Runs a command by its main name. `yes`: don't ask
pub async fn command(name: &str, args: &[String], out: Out) -> Result<()> {
    let yes = args.iter().any(|a| a == "--yes" || a == "-y");
    let args: Vec<&str> = args.iter().map(String::as_str).filter(|a| *a != "--yes" && *a != "-y").collect();
    let (first, rest) = (args.first().copied().unwrap_or_default(), args.get(1..).unwrap_or_default().join(" "));
    let all = args.join(" ");
    let (look, w) = (out.look, out.width());
    match name {
        "help" => match crate::commands::find(first).filter(|_| !first.is_empty()) {
            Some(c) => out.print(&report::help_for(c, &look)),
            None => out.print(&report::help(false, &look)),
        },
        "status" if first == "--json" => println!("{}", serde_json::to_string_pretty(&app::status())?),
        "status" => out.print(&report::status(None, &look)),
        "hardware" => out.print(&report::hardware(&ops::hardware().await?, &EngineState::Off, &look)),
        "models" | "model" => models(name, first, &rest, yes, out).await?,
        "abl" => abl(&all, yes, out).await?,
        "engine" => engine_address(first, &rest, out).await?,
        "policy" => out.print(&report::policy(&look)),
        "proxy" => match first {
            "" => out.print(&report::proxy(&look)),
            "hold" => set(out, "hold", if rest.is_empty() { "on" } else { &rest })?,
            "allow" => out.ok(table::set_site(&rest, Rule::Allow)?.1),
            "block" => out.ok(table::set_site(&rest, Rule::Block)?.1),
            "forget" => out.ok(table::set_site(&rest, Rule::Forget)?.1),
            _ => bail!("{} proxy [hold on|off] [allow|block|forget <site>]", brand::COMMAND),
        },
        "guard" => {
            let store = phobic_core::store::Store::open(&paths::home().join("history.db"))?;
            let n = first.parse().unwrap_or(200);
            out.print(&report::events(&store.events(None, None, n)?, report::Show::named(first), w, &look));
        }
        "sandbox" => hold(first, &rest, yes, out).await?,
        "theme" => match first {
            "" => {
                let s = Settings::load();
                out.print(&report::themes_list(&s.effects.scheme, look.light, &look));
                out.dim(format!("{} theme <name>", brand::COMMAND));
            }
            "off" | "terminal" => set(out, "colours", "off")?,
            name => {
                let t = if name == "auto" { "" } else { &themes::named(name).with_context(|| format!("There is no theme called {name}."))?.name };
                let mut s = Settings::load();
                (s.effects.scheme, s.effects.theme) = (t.into(), true);
                s.save()?;
                Out::new(out.caps).ok(format!("Theme: {}. The desktop app uses it too.", if t.is_empty() { "automatic" } else { t }));
            }
        },
        "eye" => match first {
            "" => {
                let s = Settings::load();
                let mut l = vec![head("Eye and look", &look)];
                l.extend(table::ALL.iter().filter(|e| e.group == "Eye and look").map(|e| pair(e.key, table::shown(&s, e), e.about, &look)));
                out.print(&l);
            }
            "on" | "off" => set(out, "eye", first)?,
            "still" => set(out, "low-motion", if rest == "off" { "off" } else { "on" })?,
            "size" => set(out, "eye-size", &rest)?,
            _ => bail!("{} eye [on|off|still|size 140-440]", brand::COMMAND),
        },
        "settings" => match (first, rest.as_str()) {
            ("", _) => out.print(&report::settings(&look)),
            (key, "") => out.print(&report::setting(key, &look).with_context(|| format!("There is no setting called {key}."))?),
            (key, value) => {
                if key == "sandbox" && matches!(value, "off" | "no" | "false") && !yes && !out.yes("A program the agent starts could then ignore the guard, or change files outside your project. Switch it off?", false) {
                    bail!("Nothing was changed. --yes does it without a question.");
                }
                set(out, key, value)?
            }
        },
        "sessions" | "search" => {
            let store = phobic_core::store::Store::open(&paths::home().join("history.db"))?;
            let projects = store.projects()?;
            if !all.is_empty() {
                for h in store.search(&all, 30)? {
                    out.print(&[Line::of(format!("  {}  ", view::flat(&h.title, 50)), look.text()).add(view::flat(&h.snippet.chars().filter(|c| !c.is_control()).collect::<String>(), 90), look.dim()).cut(w)]);
                }
                return Ok(());
            }
            let here = phobic_core::policy::plain(std::fs::canonicalize(std::env::current_dir()?)?).display().to_string();
            for s in store.sessions()?.iter().filter(|s| s.turns > 0 && !s.archived).take(40) {
                let p = projects.iter().find(|p| p.id == s.project);
                let mine = p.is_some_and(|p| p.path.eq_ignore_ascii_case(&here));
                out.print(&[Line::of(if mine { "● " } else { "  " }, look.s(look.ok)).add(format!("{}  ", &s.id[..8.min(s.id.len())]), look.dim()).add(format!("{:<52} ", view::flat(&s.title, 50)), look.text()).add(format!("{:<18} {:>6}", view::flat(&p.map(|p| p.name.clone()).unwrap_or_default(), 18), view::ago(s.updated)), look.dim()).cut(w)]);
            }
            out.dim(format!("{0} -c  continues the last one here,  {0} -r <id>  any of them.  ●: this folder", brand::COMMAND));
        }
        other => bail!("`{other}` works inside a session: start {} and type /{other}", brand::COMMAND),
    }
    Ok(())
}

fn set(out: Out, key: &str, value: &str) -> Result<()> {
    let e = table::find(key).with_context(|| format!("There is no setting called {key}."))?;
    let (s, _) = table::set(e, value)?;
    out.ok(format!("{}: {}", e.name, table::shown(&s, e)));
    Ok(())
}

async fn models(name: &str, first: &str, rest: &str, yes: bool, out: Out) -> Result<()> {
    let look = out.look;
    if first == "search" {
        for r in library::hub_search(rest).await? {
            out.print(&[repo(&r, &look)]);
        }
        out.dim("Choose and download one with /models search inside a session: it shows the files and what fits.");
        return Ok(());
    }
    let hw = ops::hardware().await?;
    let list = library::all(&hw);
    match first {
        "" | "list" => {
            out.print(&report::models(&list, &look));
            out.dim(format!("{0} model <name>  uses one,  {0} models install <name>  downloads one", brand::COMMAND));
        }
        "install" => {
            let m = ops::pick(&list, rest)?;
            if !m.installed {
                install(m, yes, out).await?;
            }
            choose(m, &hw, out)?;
        }
        "remove" => {
            let m = ops::pick(&list, rest)?;
            if !yes && !out.yes(&format!("Remove {}?", m.name), false) {
                bail!("Nothing was removed. --yes does it without a question.");
            }
            library::remove(&m.id)?;
            out.ok(format!("{} is removed.", m.name));
        }
        "add" => {
            out.dim("Checking the file…");
            let id = library::add_file(std::path::Path::new(rest.trim_matches('"')), "", "").await?;
            out.ok(format!("Added as {id}. It stays where it is."));
        }
        "original" => {
            let m = if rest.is_empty() { list.iter().find(|m| m.in_use).context("Choose a model first, or name one.")? } else { ops::pick(&list, rest)? };
            let o = library::original_of(&m.id).await?;
            out.print(&[head(&format!("{} was made from {}", m.name, o.name), &look)]);
            if let Some(l) = o.listed.as_ref().and_then(|id| list.iter().find(|m| m.id == *id)) {
                out.print(&[Line::of(format!("  {} is in the list of models: ", l.name), look.text()).add(format!("{} models install {}", brand::COMMAND, l.id), look.s(look.accent))]);
            }
            for r in &o.copies {
                out.print(&[repo(r, &look)]);
            }
            if o.copies.is_empty() && o.listed.is_none() {
                out.dim("Nobody offers a copy of it that this app can use.");
            } else if !o.copies.is_empty() {
                out.dim("Choose and download one with /models original inside a session: it shows the files and what fits.");
            }
        }
        "load" | "unload" => bail!("The model is loaded while a session needs it. Inside one: /model {first}"),
        _ => {
            let words = if rest.is_empty() { first.to_string() } else { format!("{first} {rest}") };
            let m = ops::pick(&list, &words)?;
            if !m.installed {
                if name == "model" {
                    bail!("{} is not downloaded yet: {} models install {}", m.name, brand::COMMAND, m.id);
                }
                out.print(&report::models(std::slice::from_ref(m), &look));
                return Ok(());
            }
            choose(m, &hw, out)?;
        }
    }
    Ok(())
}
fn choose(m: &LibraryModel, hw: &phobic_core::hw::Hardware, out: Out) -> Result<()> {
    let s = library::choose(&m.id)?;
    let n = report::need(&s, hw, Settings::load().context);
    out.ok(format!("{} answers from now on.", m.name));
    out.dim(format!("  It takes {}. {}", n.words(), n.plan.note));
    Ok(())
}
async fn install(m: &LibraryModel, yes: bool, out: Out) -> Result<()> {
    let look = out.look;
    out.print(&[pair("download", gb(m.size_mb as u64), &format!("from huggingface.co/{}, checked against its SHA-256", m.source), &look), pair("licence", m.license.clone(), "", &look), pair("here", report::model_facts(m), if m.tested { "tested by us" } else { "not tested by us" }, &look)]);
    if !m.fits_disk {
        bail!("There isn't enough free disk space for {}.", m.name);
    }
    if !yes && !out.yes(&format!("Download {}?", m.name), true) {
        bail!("Nothing was downloaded. --yes does it without a question.");
    }
    if !engine::installed() {
        app::install_engine(&*out.progress("engine")).await?;
    }
    app::install_model(&m.id, &*out.progress("model")).await
}

/// A repository in a list
fn repo(r: &library::HubRepo, look: &Look) -> Line {
    Line::of(format!("  {:<60} ", r.id), look.text()).add(format!("{:>9} downloads  {}{}", r.downloads, r.license, if r.gated { "  needs an account" } else { "" }), look.dim()).add(if r.altered { "  refusals removed" } else { "" }, look.s(look.ember))
}

async fn abl(words: &str, yes: bool, out: Out) -> Result<()> {
    let look = out.look;
    let hw = ops::hardware().await?;
    // how the command was called before
    let (facts, what, title) = match ops::wish(words.trim_start_matches("--file").trim()) {
        Wish::Find(m) => {
            let t = ops::target(&m).await?;
            let list = ops::found(&t).await?;
            if list.is_empty() {
                out.say(format!("Nobody has published one for {} that can be used here. {} abl  builds one.", t.name, brand::COMMAND));
            } else {
                out.print(&[head(&format!("Ready-made for {}", t.name), &look)]);
                out.print(&report::ready(&list, &look));
                out.dim(format!("  {} abl import <maker/Repo>  compares one with your model, tests it, and uses it if it works", brand::COMMAND));
            }
            return Ok(());
        }
        Wish::Remove(m) => {
            let t = ops::target(&m).await?;
            let p = phobic_core::profile::for_model(&t.sha256).with_context(|| format!("{} has no abliteration file.", t.name))?;
            if !yes && !out.yes(&format!("Take the abliteration file of {} away?", t.name), false) {
                bail!("Nothing was removed. --yes does it without a question.");
            }
            phobic_core::profile::remove(&p.model_sha256)?;
            out.ok(format!("Removed. A copy is kept in {}.", view::path(&phobic_core::profile::earlier().display().to_string())));
            return Ok(());
        }
        Wish::Test(m) => (vec![], Do::Test(ops::target(&m).await?), "How often does it refuse?"),
        Wish::Import(file, m) => {
            if file.is_empty() {
                bail!("{0} abl import <file.gguf>  or  {0} abl import <maker/Repo>", brand::COMMAND);
            }
            let t = ops::target(&m).await?;
            let all = ops::ready_made(&file, &std::env::current_dir()?).await?;
            let [from] = &all[..] else {
                out.print(&[head("It has several files", &look)]);
                out.print(&report::ready(&all.iter().filter_map(|f| if let From::Hub(r) = f { Some(r.clone()) } else { None }).collect::<Vec<_>>(), &look));
                bail!("Say which one: {} abl import <maker/Repo/file.gguf>", brand::COMMAND);
            };
            let (facts, plan) = ops::import_facts(&t, from, &hw, &look)?;
            (facts, Do::Import(t, from.clone(), plan), "Use a ready-made abliteration file")
        }
        w => {
            let t = ops::target(&if let Wish::Build(m) = w { m } else { String::new() }).await?;
            let (facts, plan) = ops::build_facts(&t, &hw, &look)?;
            (facts, Do::Build(t, plan), "Build an abliteration file")
        }
    };
    out.print(&[head(title, &look)]);
    out.print(&facts);
    if !yes && !out.yes("Start?", matches!(what, Do::Test(_))) {
        bail!("Nothing was started. --yes starts without a question.");
    }
    if report::usage().1 > 0 {
        bail!("A model is loaded right now, by the desktop app or another session. Unload it there first (/model unload): this needs the GPU for itself.");
    }
    let last = std::sync::Mutex::new(u32::MAX);
    let sink: phobic_core::studio::Sink = Arc::new(move |p: phobic_core::studio::Progress| {
        let mut l = last.lock().unwrap();
        if *l != p.at {
            *l = p.at;
            out.print(&[Line::of("▸ ", look.s(look.ember).bold()).add(p.step(), look.strong())]);
        }
        if let Some(t) = measured(&p.note).filter(|_| !matches!(p.step(), "Writing candidates" | "Comparing it with the model")) {
            out.dim(format!("    {t}"));
        }
    });
    out.dim("  Ctrl+C cancels it. Nothing changes until it is finished.");
    let name = what.model().to_string();
    let work = async {
        Ok(match what {
            Do::Build(t, plan) => Done::File(ops::build(t, plan, sink).await?),
            Do::Import(t, from, plan) => Done::File(ops::import(t, from, plan, out.progress("file"), sink).await?),
            Do::Test(t) => Done::Share(ops::test(t, &hw, sink).await?),
        })
    };
    let done: Result<Done> = tokio::select! {
        r = work => r,
        _ = tokio::signal::ctrl_c() => bail!("Cancelled. Everything is as it was."),
    };
    let mut l = vec![Line::new()];
    match done? {
        Done::File(o) => {
            l.push(head(&format!("{name}, ready after {:.0} min", (o.seconds / 60.0).max(1.0)), &look));
            l.extend(report::profile(&o.profile, Some(o.base_refusal), &look));
            l.push(Line::of(format!("  {} --unrestricted  starts with refusals off, /mode switches inside a session.", brand::COMMAND), look.quiet()));
        }
        Done::Share((at_once, thinking)) => l.push(report::refuses(&name, at_once, thinking, &look)),
    }
    out.print(&l);
    Ok(())
}
/// A line for each thing that was measured, not for every question: "strength 1, question 48 of 48"
fn measured(note: &str) -> Option<&str> {
    let Some((what, n)) = note.split_once("question ") else { return Some(note).filter(|n| !n.is_empty()) };
    let (done, all) = n.split_once(" of ")?;
    Some(what.trim_end_matches([',', ' '])).filter(|w| done == all && !w.is_empty())
}

enum Do {
    Build(ops::Target, app::Plan),
    Import(ops::Target, From, app::Plan),
    Test(ops::Target),
}
impl Do {
    fn model(&self) -> &str {
        match self { Do::Build(t, _) | Do::Import(t, _, _) | Do::Test(t) => &t.name }
    }
}
enum Done {
    File(phobic_core::studio::Outcome),
    Share((f64, Option<f64>)),
}

async fn engine_address(url: &str, model: &str, out: Out) -> Result<()> {
    let mut s = Settings::load();
    match url {
        "" => {
            out.print(&[pair("engine", if s.engine_url.is_empty() { "built in".into() } else { s.engine_url.clone() }, &s.engine_model, &out.look), Line::of(format!("  {} engine http://127.0.0.1:1234 [model]   or: built-in", brand::COMMAND), out.look.dim())]);
            return Ok(());
        }
        "built-in" | "builtin" | "off" | "none" => {
            (s.engine_url, s.engine_model) = (String::new(), String::new());
            s.save()?;
            out.ok("The built-in engine is used.");
        }
        url => {
            // it has to answer before it is kept
            let e = engine::Engine::connect(url, model, s.context).await?;
            (s.engine_url, s.engine_model) = (url.into(), model.into());
            s.save()?;
            out.ok(format!("Connected: {}. The guard works the same with it.", e.external_model().unwrap_or("the engine's model")));
        }
    }
    Ok(())
}

async fn hold(what: &str, rest: &str, yes: bool, out: Out) -> Result<()> {
    let look = out.look;
    match what {
        "setup" => {
            out.print(&[
                head("Let the system hold the agent's commands", &look),
                Line::of("  - two local accounts that only run the agent's commands, hidden from the sign-in screen", look.quiet()),
                Line::of("  - firewall rules that cut them off from the network, except through the guard", look.quiet()),
                Line::of("  - they may read the developer tools on your PATH, and nothing else in your profile", look.quiet()),
            ]);
            if cfg!(windows) {
                out.dim("  Windows asks for admin rights once. `sandbox remove` takes everything back.");
            }
            if !yes && !out.yes("Set it up?", true) {
                bail!("Nothing was set up.");
            }
            for s in sandbox::setup(false)? {
                out.ok(s);
            }
        }
        "remove" => {
            if !yes && !out.yes("Remove the sandbox with its accounts and rules?", false) {
                bail!("Nothing was removed.");
            }
            for s in sandbox::remove()? {
                out.ok(s);
            }
        }
        "test" => {
            let l = ops::break_out().await?;
            out.print(&report::probes(&l, &look));
            if l.iter().any(|p| !p.2 && !p.3) {
                bail!("Not everything held. Run the setup again.");
            }
        }
        "on" => set(out, "sandbox", "on")?,
        "off" => {
            if !yes && !out.yes("A program the agent starts could then ignore the guard, or change files outside your project. Switch it off?", false) {
                bail!("Nothing was changed.");
            }
            set(out, "sandbox", "off")?
        }
        "run" => return in_sandbox(rest, out).await,
        _ => {
            let s = sandbox::status();
            out.print(&[if s.enforced { Line::of("✓ ", look.s(look.ok)).add("Commands are held by the operating system.", look.text()) } else { Line::of("! ", look.s(look.need)).add(format!("Not held: {}", s.reason), look.text()) }]);
            for t in &s.tools {
                out.print(&[pair("may read", view::path(t), "", &look)]);
            }
            for t in &s.projects {
                out.print(&[pair("may change", view::path(t), "", &look)]);
            }
        }
    }
    Ok(())
}

/// Runs one command in the sandbox and shows its raw result: for checking that a tool works there.
async fn in_sandbox(cmdline: &str, out: Out) -> Result<()> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    let started = std::time::Instant::now();
    let (mut cmd, input) = sandbox::command(cmdline, &std::env::current_dir()?, &[], false)?;
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    child.stdin.take().unwrap().write_all(&input).await?;
    let o = child.wait_with_output().await?;
    print!("{}", String::from_utf8_lossy(&o.stdout));
    eprint!("{}", String::from_utf8_lossy(&o.stderr));
    out.dim(format!("[exit {} in {:.2} s]", o.status.code().unwrap_or(-1), started.elapsed().as_secs_f64()));
    Ok(())
}

/// The first start: what it is for, what this computer has, and a model that fits.
pub async fn setup(out: Out) -> Result<()> {
    let look = out.look;
    if !io::stdin().is_terminal() {
        bail!("The setup asks a few questions, so it needs a terminal. Without one: {0} models install <name> --yes", brand::COMMAND);
    }
    out.print(&[Line::new(), Line::of("Welcome. ", look.s(look.accent).bold()).add("This sets up PHOBIC, a coding agent that runs entirely on this computer.", look.text()), Line::new()]);
    let mut s = Settings::load();
    out.say("What will you mostly use it for?");
    for (i, (_, label)) in catalog::PURPOSES.iter().enumerate() {
        out.print(&[Line::of(format!("  {}  ", i + 1), look.s(look.accent)).add(*label, look.text())]);
    }
    let pick = out.ask(&format!("1 to {} [1]: ", catalog::PURPOSES.len())).parse::<usize>().unwrap_or(1).clamp(1, catalog::PURPOSES.len());
    s.purpose = Some(catalog::PURPOSES[pick - 1].0.to_string());
    out.print(&[Line::new(), Line::of("To recommend a model that runs well here, the app can look at your graphics card, memory and disk.", look.text()), Line::of("That stays on your computer. It first downloads the model engine (llama.cpp, 37 MB, checked).", look.dim())]);
    s.hardware_consent = out.yes("Look at the hardware?", true);
    s.save()?;
    if !engine::installed() {
        app::install_engine(&*out.progress("engine")).await?;
    }
    let mut hw = ops::hardware().await?;
    if !s.hardware_consent {
        let vram: u64 = out.ask("GPU memory in GB (0 if none) [0]: ").parse().unwrap_or(0);
        hw.ram_mb = out.ask("RAM in GB [16]: ").parse().unwrap_or(16) * 1024;
        hw.gpus = if vram > 0 { vec![phobic_core::hw::Gpu { device: String::new(), name: "GPU".into(), vram_mb: vram * 1024, free_mb: vram * 1000, integrated: false }] } else { vec![] };
    }
    let list = library::all(&hw);
    let fits: Vec<_> = list.iter().filter(|m| m.placement.is_some() && !m.yours).take(4).collect();
    if fits.is_empty() {
        bail!("No model of the catalog fits into this computer's memory. If an engine is already running: {} engine http://127.0.0.1:1234", brand::COMMAND);
    }
    out.print(&[Line::new(), head("Recommended for this computer", &look)]);
    for (i, m) in fits.iter().enumerate() {
        out.print(&[Line::of(format!("  {}  ", i + 1), look.s(look.accent)).add(m.name.clone(), look.strong()).add(format!("  {}{}", report::model_facts(m), if m.installed { "  already here" } else { "" }), look.quiet()), Line::of(format!("     {}", m.note), look.dim())]);
    }
    let n = out.ask(&format!("1 to {} [1]: ", fits.len())).parse::<usize>().unwrap_or(1).clamp(1, fits.len());
    let m = fits[n - 1];
    if !m.installed {
        install(m, false, out).await?;
    }
    library::choose(&m.id)?;
    out.ok(format!("{} is ready.", m.name));
    match app::status().profile {
        Some(p) => out.dim(format!("  It has a tested refusal switch (strength {}): /mode", p.recommended)),
        None => out.dim("  Its refusals can't be switched off yet. /abl builds or finds what that needs, when you want it."),
    }
    out.print(&[Line::new(), Line::of(brand::COMMAND, look.s(look.accent).bold()).add("  in any folder starts it.", look.text()), Line::of("", Style::default())]);
    Ok(())
}
