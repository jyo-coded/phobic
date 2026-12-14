//! The command line: an interactive coding agent in the terminal, and the same commands for scripts.
//!
//!   phobic                   work on the current folder
//!   phobic "fix the tests"   the same, and start with this
//!   phobic run "<task>"      one task, then exit
//!   phobic <command>         everything in `commands.rs` that is marked for the shell
//!
//! It sits on the same core, history and settings as the desktop app.

use phobic_core::policy::Permission;
use phobic_core::{app, store::Store};
use anyhow::{bail, Context, Result};

mod brand;
mod commands;
mod ops;
mod plain;
mod report;
mod settings;
mod shell;
mod tui;
mod view;

use shell::Out;
use tui::app::Begin;
use tui::caps::{self, Wish};

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    let called = std::path::Path::new(&args.remove(0)).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    // a copy or a link called `abl` is the command of that name
    if called == "abl" {
        args.insert(0, "abl".into());
    }
    find_home();
    tie_together();
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().expect("could not start");
    let code = runtime.block_on(start(args));
    // a key that is being waited for would hold up the end
    runtime.shutdown_background();
    phobic_core::studio::tidied();
    std::process::exit(code);
}

/// Whatever this program starts ends with it, also when it is killed or its window is closed: the engine, the tool that
/// reads a model, commands. Nothing stays behind in memory or on the GPU.
fn tie_together() {
    #[cfg(windows)]
    {
        if let Some(job) = phobic_core::job::Job::new() {
            job.assign(std::process::id());
            std::mem::forget(job); // the system closes it when the process is gone
        }
        // a program that started us may have had Ctrl+C switched off, and that is inherited
        unsafe { windows_sys::Win32::System::Console::SetConsoleCtrlHandler(None, 0) };
    }
}

/// The command line can share the data of an app that is somewhere else: a file `phobic.home` beside it names the folder
/// (`agent.home` before the product had its name).
/// `PHOBIC_HOME` is stronger. The same goes for the tool that the Studio needs.
fn find_home() {
    let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) else { return };
    if phobic_core::paths::var("HOME").is_none() {
        if let Some(home) = ["phobic.home", "agent.home"].iter().find_map(|f| std::fs::read_to_string(dir.join(f)).ok()).map(|t| t.trim().trim_start_matches('\u{feff}').to_string()).filter(|t| !t.is_empty()) {
            std::env::set_var("PHOBIC_HOME", dir.join(home));
        }
    }
    if let Some(tool) = ops::capture_tool() {
        std::env::set_var("PHOBIC_CAPTURE", tool);
    }
}

async fn start(mut args: Vec<String>) -> i32 {
    let wish = Wish { no_color: flag(&mut args, "--no-color"), ascii: flag(&mut args, "--ascii"), still: flag(&mut args, "--no-motion"), plain: flag(&mut args, "--plain") };
    let caps = caps::find(wish);
    let out = Out::new(caps);
    match go(args, out).await {
        Ok(code) => code,
        Err(e) => {
            let l = view::notice(phobic_core::store::Level::Error, &format!("{e:#}"), None, out.width(), &out.look);
            for line in l {
                let mut t = String::new();
                tui::style::write(&mut t, &line, out.caps.depth, out.caps.unicode);
                eprintln!("{t}");
            }
            1
        }
    }
}

/// Takes `--name` out of the arguments.
fn flag(args: &mut Vec<String>, name: &str) -> bool {
    // what comes after a task belongs to it
    args.iter().position(|a| a == name).map(|i| args.remove(i)).is_some()
}
fn option(args: &mut Vec<String>, name: &str) -> Option<String> {
    let i = args.iter().position(|a| a == name)?;
    args.remove(i);
    (i < args.len()).then(|| args.remove(i))
}
/// `--unrestricted`, perhaps with a strength
fn refusals(args: &mut Vec<String>) -> Option<Option<String>> {
    let i = args.iter().position(|a| a == "--unrestricted")?;
    args.remove(i);
    let value = args.get(i).filter(|v| v.parse::<f32>().is_ok() || *v == "strong").cloned();
    if value.is_some() {
        args.remove(i);
    }
    Some(value)
}

async fn go(mut args: Vec<String>, out: Out) -> Result<i32> {
    let first = args.first().cloned().unwrap_or_default();
    match first.as_str() {
        "-h" | "--help" => out.print(&report::help(false, &out.look)),
        "-V" | "--version" | "version" => println!("{} {}", brand::COMMAND, env!("CARGO_PKG_VERSION")),
        "setup" => shell::setup(out).await?,
        "run" if args.get(1).is_some_and(|a| a == "--help" || a == "-h") => out.print(&report::help(false, &out.look)),
        "run" => {
            args.remove(0);
            return run_once(args, out).await;
        }
        w if w.starts_with('-') && args.iter().any(|a| a == "-p") => {
            flag(&mut args, "-p");
            return run_once(args, out).await;
        }
        // a sentence is a message, not a command
        w if !w.starts_with('-') && !w.contains(' ') && !w.is_empty() => {
            let Some(c) = commands::find(w) else {
                let near = commands::nearest(w).map(|c| format!(" Did you mean `{}`?", c.name)).unwrap_or_default();
                bail!("There is no command `{w}`.{near} To send it as a message: {} \"{}\"", brand::COMMAND, args.join(" "));
            };
            args.remove(0);
            if args.first().is_some_and(|a| a == "--help" || a == "-h") {
                out.print(&report::help_for(c, &out.look));
            } else {
                shell::command(c.name, &args, out).await?;
            }
        }
        _ => return interactive(args, out).await,
    }
    Ok(0)
}

/// A session by the beginning of its id, or the last one of this folder.
fn session(id: Option<&str>) -> Result<String> {
    let store = Store::open(&phobic_core::paths::home().join("history.db"))?;
    let here = phobic_core::policy::plain(std::fs::canonicalize(std::env::current_dir()?)?).display().to_string();
    let projects = store.projects()?;
    let mut list = store.sessions()?.into_iter().filter(|s| s.turns > 0);
    match id {
        Some(id) => list.find(|s| s.id.starts_with(id)).map(|s| s.id).with_context(|| format!("There is no session {id}. `{} sessions` shows them.", brand::COMMAND)),
        None => list.filter(|s| projects.iter().any(|p| p.id == s.project && p.path.eq_ignore_ascii_case(&here))).max_by_key(|s| s.updated).map(|s| s.id).context("There is no earlier session in this folder."),
    }
}

async fn interactive(mut args: Vec<String>, out: Out) -> Result<i32> {
    let mut open = None;
    if flag(&mut args, "-c") || flag(&mut args, "--continue") {
        open = Some(session(None)?);
    }
    if let Some(id) = option(&mut args, "-r").or_else(|| option(&mut args, "--resume")) {
        open = Some(session(Some(&id))?);
    }
    let off = refusals(&mut args).is_some();
    let permission = if flag(&mut args, "--plan") { Some(Permission::Plan) } else if flag(&mut args, "--ask") { Some(Permission::Ask) } else { None };
    if let Some(a) = args.iter().find(|a| a.starts_with('-')) {
        bail!("Unknown option {a}. `{} help` shows them.", brand::COMMAND);
    }
    let message = Some(args.join(" ")).filter(|m| !m.trim().is_empty());
    if out.caps.live {
        tui::app::run(out.caps, Begin { message, open, off, permission }).await?;
        return Ok(0);
    }
    if !app::status().ready {
        shell::setup(out).await?;
    }
    let mut t = plain::Term::open(out, false, open.as_deref()).await?;
    if let Some(p) = permission {
        t.permission(p).await?;
    }
    if off {
        t.mode(true, None).await?;
    }
    if let Some(m) = message {
        t.turn(&m).await?;
    }
    t.interactive().await?;
    Ok(0)
}

/// One task, then exit: 0 if it ended well, 1 if not.
async fn run_once(mut args: Vec<String>, out: Out) -> Result<i32> {
    let (url, context) = (option(&mut args, "--engine-url"), option(&mut args, "--context"));
    let (plan, ask, json) = (flag(&mut args, "--plan"), flag(&mut args, "--ask"), flag(&mut args, "--json"));
    let open = if flag(&mut args, "-c") || flag(&mut args, "--continue") { Some(session(None)?) } else { None };
    let off = refusals(&mut args);
    let mut task = args.join(" ");
    if task.trim() == "-" {
        task = std::io::read_to_string(std::io::stdin())?;
    }
    if task.trim().is_empty() {
        bail!("What should it do? Example: {} run \"fix the failing tests\"", brand::COMMAND);
    }
    if !app::status().ready && url.is_none() {
        bail!("No model is set up yet: {} setup", brand::COMMAND);
    }
    let mut t = plain::Term::open(out, json, open.as_deref()).await?;
    if url.is_some() || context.is_some() {
        t.hub.use_engine(url.unwrap_or_default(), context.and_then(|c| c.parse().ok()).unwrap_or(0));
    }
    if plan || ask {
        t.permission(if plan { Permission::Plan } else { Permission::Ask }).await?;
    }
    if let Some(v) = off {
        t.mode(true, plain::strength(v.as_deref())?).await?;
    }
    let ok = t.turn(&task).await?;
    t.hub.shut_down().await;
    Ok(!ok as i32)
}
