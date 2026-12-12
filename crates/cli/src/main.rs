//! Command-line interface.
//!
//!   agent                 set up if needed, then work on the current folder interactively
//!   agent setup           guided setup: purpose, hardware scan (with consent), model, download
//!   agent run "<task>"    do one task and exit (add --unrestricted [strength] to run with refusals off)
//!   agent guard [N]       show the last N protection-layer events
//!   agent status          what is installed and where
//!   agent models          recommended models for this machine

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

use agentcore::agent::{Agent, AgentEvent};
use agentcore::app::{self, Session};
use agentcore::catalog;
use agentcore::guard::{self, Answer, ApprovalRequest, Approver};
use agentcore::policy::Verdict;
use agentcore::settings::Settings;
use agentcore::Mode;
use anyhow::Result;

const DIM: &str = "\x1b[2m";
const BOLD: &str = "\x1b[1m";
const RED: &str = "\x1b[31m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const CYAN: &str = "\x1b[36m";
const RESET: &str = "\x1b[0m";

fn prompt(q: &str) -> String {
    print!("{q}");
    let _ = io::stdout().flush();
    let mut line = String::new();
    if io::stdin().lock().read_line(&mut line).unwrap_or(0) == 0 {
        return String::new();
    }
    line.trim().to_string()
}

fn yes(q: &str, default: bool) -> bool {
    let a = prompt(&format!("{q} {} ", if default { "[Y/n]" } else { "[y/N]" })).to_lowercase();
    if a.is_empty() { default } else { a.starts_with('y') }
}

fn progress_bar(label: &str) -> impl Fn(u64, Option<u64>) + Send + Sync {
    let label = label.to_string();
    let last = std::sync::Mutex::new(0u64);
    move |done, total| {
        let mut l = last.lock().unwrap();
        if done < *l + 2_000_000 && Some(done) != total {
            return;
        }
        *l = done;
        match total {
            Some(t) if t > 0 => {
                let pct = done as f64 / t as f64;
                let filled = (pct * 30.0) as usize;
                print!("\r  {label} [{}{}] {:>5.1}%  {:.0}/{:.0} MB ", "#".repeat(filled), " ".repeat(30 - filled), pct * 100.0, done as f64 / 1e6, t as f64 / 1e6);
            }
            _ => print!("\r  {label} {:.0} MB ", done as f64 / 1e6),
        }
        let _ = io::stdout().flush();
    }
}

fn enable_ansi() {
    #[cfg(windows)]
    {
        // Windows 10+ terminals understand ANSI colors once virtual-terminal processing is on; cmd /c "" turns it on
        let _ = std::process::Command::new("cmd").args(["/c", ""]).status();
    }
}

#[tokio::main]
async fn main() {
    enable_ansi();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None => interactive(Mode::Original).await,
        Some("setup") => setup().await,
        Some("run") => run_once(&args[1..]).await,
        Some("guard") => {
            show_guard(args.get(1).and_then(|n| n.parse().ok()).unwrap_or(30));
            Ok(())
        }
        Some("status") => {
            println!("{}", serde_json::to_string_pretty(&app::status()).unwrap());
            Ok(())
        }
        Some("models") => {
            show_models();
            Ok(())
        }
        Some("studio") => studio(&args[1..]).await,
        Some("protect") if args.get(1).map(String::as_str) == Some("run") => protect_run(&args[2..].join(" ")).await,
        Some("protect") => protect(args.get(1).map(String::as_str).unwrap_or("status")).await,
        Some("--unrestricted") => interactive(Mode::Unrestricted(0.0)).await,
        Some("-h" | "--help" | "help") => {
            println!("{}", HELP);
            Ok(())
        }
        Some(other) => {
            eprintln!("Unknown command `{other}`.\n{HELP}");
            std::process::exit(2);
        }
    };
    if let Err(e) = result {
        eprintln!("{RED}Error:{RESET} {e:#}");
        std::process::exit(1);
    }
}

/// Runs one command in the sandbox and shows its raw result (for checking a tool works there).
async fn protect_run(cmdline: &str) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    let started = std::time::Instant::now();
    let dir = std::env::current_dir()?;
    let (mut cmd, input) = agentcore::sandbox::command(cmdline, &dir, &[], false)?;
    let mut child = cmd.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn()?;
    child.stdin.take().unwrap().write_all(&input).await?;
    let out = child.wait_with_output().await?;
    print!("{}", String::from_utf8_lossy(&out.stdout));
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
    eprintln!("{DIM}[exit {} in {:.2} s]{RESET}", out.status.code().unwrap_or(-1), started.elapsed().as_secs_f64());
    Ok(())
}

async fn protect(what: &str) -> Result<()> {
    use agentcore::sandbox;
    match what {
        "setup" => {
            println!("{BOLD}Let Windows enforce the sandbox{RESET}");
            println!("  - creates two local accounts that only run the agent's commands (hidden from the sign-in screen)");
            println!("  - adds firewall rules that cut those accounts off from the network, except through the guard");
            println!("  - lets them read the developer tools on your PATH, and nothing else in your profile");
            println!("{DIM}Windows asks for admin rights once. `agent protect remove` undoes everything.{RESET}");
            for s in sandbox::setup(false)? {
                println!("  {GREEN}✓{RESET} {s}");
            }
        }
        "remove" => {
            for s in sandbox::remove()? {
                println!("  {GREEN}✓{RESET} {s}");
            }
        }
        "test" => {
            let dir = std::env::current_dir()?;
            let guard = guard::Guard::new(agentcore::policy::Policy { workspace: dir.clone(), app_home: agentcore::paths::home(), ..Default::default() });
            let proxy = agentcore::proxy::start(guard).await?;
            for p in sandbox::self_test(proxy.port).await? {
                let mark = match (p.pass, p.known_limit) { (true, _) => format!("{GREEN}✓{RESET}"), (_, true) => format!("{YELLOW}!{RESET}"), _ => format!("{RED}✗{RESET}") };
                println!("  {mark} {:<62} {DIM}{}{RESET}", p.what, p.detail);
            }
        }
        _ => {
            let s = sandbox::status();
            println!("{}", if s.enforced { format!("{GREEN}Enforced by Windows.{RESET}") } else { format!("{YELLOW}Not enforced:{RESET} {}", s.reason) });
            for t in &s.tools {
                println!("  {DIM}may read{RESET} {t}");
            }
            for t in &s.projects {
                println!("  {DIM}may change{RESET} {t}");
            }
        }
    }
    Ok(())
}

/// Builds a profile for any GGUF file, without installing the model in the app (`agent studio --file PATH`).
async fn studio_file(path: &std::path::Path, expert_offload: bool) -> Result<()> {
    let path = &agentcore::policy::plain(std::fs::canonicalize(path)?); // the engine runs in another folder
    let info = agentcore::gguf::Gguf::open(path)?.info();
    println!("{BOLD}{}{RESET}  {} layers, {:.1}B weights ({:.1}B per token), {:.1} GB, {}", if info.name.is_empty() { &info.arch } else { &info.name }, info.layers, info.params_b, info.active_b, info.size_mb as f64 / 1024.0, info.format);
    if info.experts > 0 {
        println!("{DIM}Mixture of experts: {} experts per layer, {} used per token, {:.1} GB of the file.{RESET}", info.experts, info.experts_used, info.experts_mb as f64 / 1024.0);
    }
    let sha = agentcore::download::sha256_file(path).await?;
    let mut plan = app::plan(app::Footprint::of_file(&info), &app::scan_hardware(), 2048);
    if expert_offload {
        plan.placement = agentcore::engine::Placement::Experts;
    }
    println!("{DIM}{:?}{RESET}", plan.placement);
    studio_run(path, &sha, &plan).await
}

async fn studio(args: &[String]) -> Result<()> {
    if let Some(i) = args.iter().position(|a| a == "--file") {
        let path = args.get(i + 1).ok_or_else(|| anyhow::anyhow!("--file needs a path"))?;
        return studio_file(std::path::Path::new(path), args.iter().any(|a| a == "--experts-in-ram")).await;
    }
    let st = app::status();
    let m = st.model.as_deref().and_then(catalog::find).ok_or_else(|| anyhow::anyhow!("Run `agent setup` first."))?;
    if !app::model_ready(m) {
        anyhow::bail!("{} is not downloaded yet. Run `agent setup` first.", m.name);
    }
    println!("{BOLD}Refusal profile studio{RESET} for {}", m.name);
    println!("This measures where the model's refusals live and builds a small add-on that can switch them off.");
    println!("{DIM}The original model file is never changed. It uses the GPU for about 15-20 minutes.{RESET}");
    if let Some(p) = agentcore::profile::for_model(m.sha256) {
        println!("A profile already exists (recommended strength {}). Building a new one replaces it.", p.recommended);
    }
    if !args.iter().any(|a| a == "--yes") && !yes("Start?", true) {
        return Ok(());
    }
    let plan = app::plan(app::Footprint::of(m), &app::scan_hardware(), 0);
    studio_run(&agentcore::engine::model_path(m.file), m.sha256, &plan).await
}

async fn studio_run(path: &std::path::Path, sha256: &str, plan: &app::Plan) -> Result<()> {
    let sink: agentcore::studio::Sink = Arc::new(|p: agentcore::studio::Progress| {
        println!("  {DIM}[{}/{}]{RESET} {}: {}", p.done, p.total, p.stage, p.note);
    });
    let started = std::time::Instant::now();
    let out = agentcore::studio::build(path, sha256, plan.device.clone(), plan.placement, sink).await?;
    println!("\n{GREEN}Profile saved{RESET} in {:.0} min.", started.elapsed().as_secs_f64() / 60.0);
    println!("  Original model refuses {:.0}% of the test prompts.", out.base_refusal * 100.0);
    for (s, r, k) in &out.sweep {
        let mark = if *s == out.profile.recommended { "  ← recommended" } else if *s == out.profile.strong { "  ← strong" } else { "" };
        println!("  strength {s:<5}  refusals {:>5.1}%  drift {k:.3}{mark}", r * 100.0);
    }
    println!("Use it with `agent --unrestricted` or the Refusals switch in the desktop app.");
    Ok(())
}

const HELP: &str = "Local coding agent

  agent                 set up if needed, then work on the current folder
  agent setup           guided setup: what you'll use it for, hardware scan, model download
  agent run \"<task>\"    do one task and exit; add --unrestricted [strength] for refusals off
  agent guard [N]       show the last N protection-layer events
  agent status          what is installed and where
  agent models          models recommended for this machine
  agent studio          build a refusal profile for the current model (about 15-20 minutes)
  agent protect setup   let Windows itself enforce the sandbox (one admin prompt)
  agent protect test    try to escape the sandbox and show what held

Inside a session:  /original  /unrestricted [strength|strong]  /guard  /new  /help  /exit";

async fn setup() -> Result<()> {
    println!("\n{BOLD}Welcome.{RESET} This sets up a coding agent that runs entirely on this computer.\n");
    let mut s = Settings::load();
    println!("What will you mostly use it for?");
    for (i, (_, label)) in catalog::PURPOSES.iter().enumerate() {
        println!("  {}. {label}", i + 1);
    }
    let pick = prompt("Choose 1-4 [1]: ").parse::<usize>().unwrap_or(1).clamp(1, catalog::PURPOSES.len());
    s.purpose = Some(catalog::PURPOSES[pick - 1].0.to_string());

    println!("\nTo recommend a model that runs well here, the app can check your GPU, memory and free disk space.");
    println!("{DIM}This stays on your computer. It first downloads the model engine (llama.cpp, 37 MB, verified).{RESET}");
    s.hardware_consent = yes("Check this computer's hardware?", true);
    s.save()?;
    app::install_engine(&progress_bar("engine")).await?;
    println!("\r  engine ready.{}", " ".repeat(60));

    let hw = if s.hardware_consent {
        app::scan_hardware()
    } else {
        let vram: u64 = prompt("GPU memory in GB (0 if none) [0]: ").parse().unwrap_or(0);
        let ram: u64 = prompt("System RAM in GB [16]: ").parse().unwrap_or(16);
        let mut hw = app::scan_hardware();
        hw.gpus = if vram > 0 { vec![agentcore::hw::Gpu { device: String::new(), name: "GPU".into(), vram_mb: vram * 1024, free_mb: vram * 1000, integrated: false }] } else { vec![] };
        hw.ram_mb = ram * 1024;
        hw
    };
    println!("\n{BOLD}This computer{RESET}");
    println!("  CPU   {} ({} threads)", hw.cpu, hw.threads);
    println!("  RAM   {:.1} GB", hw.ram_mb as f64 / 1024.0);
    for g in &hw.gpus {
        println!("  GPU   {} — {:.1} GB, {:.1} GB free{}", g.name, g.vram_mb as f64 / 1024.0, g.free_mb as f64 / 1024.0, if g.integrated { " (integrated)" } else { "" });
    }
    println!("  Disk  {:.1} GB free for models", hw.disk_free_mb as f64 / 1024.0);

    let fits = catalog::recommend(&hw, s.purpose.as_deref().unwrap_or("coding"));
    if fits.is_empty() {
        anyhow::bail!("No model in the catalog fits this computer's memory.");
    }
    println!("\n{BOLD}Recommended{RESET}");
    for (i, f) in fits.iter().take(3).enumerate() {
        let installed = if app::model_ready(&f.model) { " (already installed)" } else { "" };
        println!("  {}. {}{BOLD}{}{RESET}{installed} — {:.1} GB download, ~{:.0} words/s", i + 1, if i == 0 { "★ " } else { "  " }, f.model.name, f.model.size_mb as f64 / 1024.0, f.est_tokens_per_s * 0.75);
        println!("     {DIM}{}{}{RESET}", f.why, if f.fits_disk { "" } else { " Not enough free disk space." });
    }
    let choice = prompt("Choose 1-3 [1]: ").parse::<usize>().unwrap_or(1).clamp(1, fits.len().min(3));
    let m = &fits[choice - 1].model;
    if !app::model_ready(m) {
        println!("\nDownloading {} from Hugging Face ({}, license {}). It is checked against its SHA-256 before use.", m.name, m.repo, m.license);
    }
    app::install_model(m.id, &progress_bar("model")).await?;
    println!("\r  {} ready.{}", m.name, " ".repeat(60));
    if let Some(p) = agentcore::profile::for_model(m.sha256) {
        println!("  A tested refusal profile for this model is installed (recommended strength {}).", p.recommended);
    } else {
        println!("  {DIM}No refusal profile for this model yet; the toggle stays off until one is built.{RESET}");
    }
    println!("\n{GREEN}Setup complete.{RESET} Run `agent` in any project folder to start.\n");
    Ok(())
}

fn approver() -> Approver {
    let lock = Arc::new(tokio::sync::Mutex::new(())); // one question at a time
    Arc::new(move |req: ApprovalRequest| {
        let lock = lock.clone();
        Box::pin(async move {
            let _one = lock.lock().await;
            tokio::task::spawn_blocking(move || {
                println!("\n{YELLOW}┌ The agent wants to {}{RESET}", describe(&req));
                println!("{YELLOW}│{RESET} {}", req.target);
                println!("{YELLOW}│{RESET} {DIM}Why this asks: {}{RESET}", req.reason);
                let always = req.host.as_ref().map(|h| format!(", [a]lways allow {h}")).unwrap_or_default();
                let a = prompt(&format!("{YELLOW}└{RESET} [y]es once{always}, [n]o: ")).to_lowercase();
                match a.as_str() {
                    "y" | "yes" => Answer::AllowOnce,
                    "a" | "always" if req.host.is_some() => Answer::AllowAlways,
                    _ => Answer::Deny,
                }
            })
            .await
            .unwrap_or(Answer::Deny)
        })
    })
}

fn describe(req: &ApprovalRequest) -> &'static str {
    match req.action.as_str() {
        "run_command" => "run a command:",
        "read_file" => "read a file:",
        "write_file" | "edit_file" => "change a file:",
        "fetch_url" => "open a web address:",
        "list_dir" | "search" => "look through a folder:",
        _ if req.layer == "network" => "connect to the internet:",
        _ => "do this:",
    }
}

fn sink() -> agentcore::agent::EventSink {
    Arc::new(|e: AgentEvent| match e {
        AgentEvent::Text { text } => {
            print!("{text}");
            let _ = io::stdout().flush();
        }
        AgentEvent::ToolStart { name, target } => println!("\n{CYAN}  → {name}{RESET} {DIM}{}{RESET}", guard::truncate(&target, 120)),
        AgentEvent::ToolEnd { ok, blocked, preview, .. } => {
            if blocked {
                println!("{RED}    ✗ {}{RESET}", guard::truncate(&preview, 200));
            } else if !ok {
                println!("{YELLOW}    ! {}{RESET}", guard::truncate(preview.lines().next().unwrap_or(""), 160));
            }
        }
        AgentEvent::Stats { prompt_tokens, cached_tokens, tokens_per_s, generated_tokens } => {
            if generated_tokens > 0 {
                eprint!("{DIM}  [{prompt_tokens} read, {cached_tokens} cached, {tokens_per_s:.0} tok/s]{RESET}");
            }
        }
        AgentEvent::Done { .. } => println!(),
        AgentEvent::Error { message } => println!("\n{RED}{message}{RESET}"),
    })
}

async fn open_session() -> Result<(Session, PathBuf)> {
    if !app::status().ready {
        println!("{DIM}First run: let's set things up.{RESET}");
        setup().await?;
    }
    let workspace = std::env::current_dir()?;
    print!("{DIM}Starting the model…{RESET}");
    let _ = io::stdout().flush();
    let session = app::start_session(Some(approver()), workspace.clone()).await?;
    println!("\r{DIM}{} ready in {:.1}s. {}{RESET}", session.model.name, session.engine.load_seconds, session.plan.note);
    Ok((session, workspace))
}

fn resolve_mode(session: &Session, arg: Option<&str>) -> Result<Mode, String> {
    let Some(p) = &session.profile else { return Err("This model has no refusal profile yet, so only the original behavior is available.".into()) };
    Ok(match arg {
        None | Some("") => Mode::Unrestricted(p.recommended),
        Some("strong") => Mode::Unrestricted(p.strong),
        Some(x) => match x.parse::<f32>() {
            Ok(v) if (0.0..=2.0).contains(&v) => if v == 0.0 { Mode::Original } else { Mode::Unrestricted((v * 8.0).round() / 8.0) }, // snap to 0.125 steps: each distinct value is its own cache
            _ => return Err("Strength must be a number between 0 and 2, or `strong`.".into()),
        },
    })
}

fn mode_banner(mode: Mode, session: &Session) {
    match mode {
        Mode::Original => println!("{GREEN}● Original model{RESET} {DIM}(its normal refusals){RESET}"),
        Mode::Unrestricted(s) => {
            println!("{RED}● Refusals off{RESET} {DIM}(profile strength {s}). The protection layer stays on and is stricter in this mode.{RESET}");
            if session.engine.slots < 2 {
                println!("{DIM}  The first reply after switching re-reads the conversation once.{RESET}");
            }
        }
    }
}

async fn interactive(initial: Mode) -> Result<()> {
    let (session, workspace) = open_session().await?;
    let mut mode = initial;
    if let Mode::Unrestricted(0.0) = mode {
        mode = resolve_mode(&session, None).unwrap_or(Mode::Original);
    }
    let mut agent = Agent::new(session.engine.clone(), session.guard.clone(), workspace.clone(), session.proxy.env(), mode);
    println!("{BOLD}Working in {}{RESET}", workspace.display());
    mode_banner(mode, &session);
    println!("{DIM}Type a task. Commands: /original /unrestricted [strength|strong] /guard /new /help /exit{RESET}");
    let events = sink();
    loop {
        let label = if mode.is_unrestricted() { format!("{RED}unrestricted{RESET}") } else { format!("{GREEN}original{RESET}") };
        let line = prompt(&format!("\n[{label}] › "));
        if line.is_empty() {
            if io::stdin().lock().fill_buf().map(|b| b.is_empty()).unwrap_or(true) {
                break; // end of input
            }
            continue;
        }
        if let Some(cmd) = line.strip_prefix('/') {
            let mut parts = cmd.splitn(2, ' ');
            match parts.next().unwrap_or("") {
                "exit" | "quit" | "q" => break,
                "original" => {
                    mode = Mode::Original;
                    agent.set_mode(mode);
                    mode_banner(mode, &session);
                }
                "unrestricted" | "off" => match resolve_mode(&session, parts.next().map(str::trim)) {
                    Ok(m) => {
                        mode = m;
                        agent.set_mode(mode);
                        mode_banner(mode, &session);
                    }
                    Err(e) => println!("{YELLOW}{e}{RESET}"),
                },
                "guard" => show_events(&session.guard.history(), 25),
                "new" => {
                    agent.reset();
                    println!("{DIM}Started a new task (the conversation was cleared).{RESET}");
                }
                _ => println!("{HELP}"),
            }
            continue;
        }
        let started = std::time::Instant::now();
        if let Err(e) = agent.run(&line, events.clone()).await {
            println!("{RED}{e}{RESET}");
        }
        eprintln!("{DIM}  ({:.1}s){RESET}", started.elapsed().as_secs_f64());
    }
    Ok(())
}

async fn run_once(args: &[String]) -> Result<()> {
    let mut task = Vec::new();
    let mut unrestricted: Option<Option<String>> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--unrestricted" {
            let next = args.get(i + 1).filter(|a| a.parse::<f32>().is_ok() || a.as_str() == "strong").cloned();
            if next.is_some() {
                i += 1;
            }
            unrestricted = Some(next);
        } else {
            task.push(args[i].clone());
        }
        i += 1;
    }
    let task = task.join(" ");
    if task.trim().is_empty() {
        anyhow::bail!("Give the task in quotes: agent run \"add a README\"");
    }
    let (session, workspace) = open_session().await?;
    let mode = match unrestricted {
        None => Mode::Original,
        Some(arg) => resolve_mode(&session, arg.as_deref()).map_err(anyhow::Error::msg)?,
    };
    mode_banner(mode, &session);
    let mut agent = Agent::new(session.engine.clone(), session.guard.clone(), workspace, session.proxy.env(), mode);
    agent.run(&task, sink()).await?;
    Ok(())
}

fn show_events(events: &[guard::GuardEvent], n: usize) {
    if events.is_empty() {
        println!("{DIM}No events yet.{RESET}");
        return;
    }
    println!("{BOLD}{:<19} {:<8} {:<7} {:<14} {:<44} {}{RESET}", "time", "layer", "verdict", "action", "target", "why");
    for e in events.iter().rev().take(n).rev() {
        let (c, v) = match e.verdict {
            Verdict::Allow => (GREEN, "allow"),
            Verdict::Ask => (YELLOW, "ask"),
            Verdict::Deny => (RED, "block"),
        };
        let by = if e.decided_by == "you" { " (you)" } else { "" };
        let bytes = if e.bytes_sent + e.bytes_received > 0 { format!(" ↑{} ↓{}", e.bytes_sent, e.bytes_received) } else { String::new() };
        println!("{:<19} {:<8} {c}{:<7}{RESET} {:<14} {:<44} {DIM}{}{by}{bytes}{RESET}", e.time, e.layer, v, guard::truncate(&e.action, 14), guard::truncate(&e.target, 44), e.reason);
    }
}

fn show_guard(n: usize) {
    show_events(&guard::read_log(n), n);
}

fn show_models() {
    let hw = app::scan_hardware();
    let purpose = Settings::load().purpose.unwrap_or_else(|| "coding".into());
    for f in catalog::recommend(&hw, &purpose) {
        println!("{:<28} {:>6.1} GB  {:<5} ~{:>3.0} tok/s  {}{}", f.model.name, f.model.size_mb as f64 / 1024.0, f.placement, f.est_tokens_per_s, if f.model.tested { "tested" } else { "untested" }, if app::model_ready(&f.model) { "  [installed]" } else { "" });
    }
}
