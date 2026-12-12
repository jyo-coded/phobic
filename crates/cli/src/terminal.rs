//! Working with the agent in a terminal, on top of the same hub (and the same history) as the desktop app.

use std::io::{self, Write};

use agentcore::guard::{truncate, Answer, ApprovalRequest, GuardEvent};
use agentcore::hub::{EngineState, Hub, SessionView, UiEvent};
use agentcore::policy::{Permission, Verdict};
use agentcore::store::{ItemBody, Level, ToolState};
use agentcore::{app, Mode};
use anyhow::{bail, Result};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use crate::{prompt, yes, BOLD, CYAN, DIM, GREEN, RED, RESET, YELLOW};

pub struct Term {
    pub hub: Hub,
    events: UnboundedReceiver<UiEvent>,
    session: SessionView,
}

impl Term {
    pub async fn open() -> Result<Term> {
        let (tx, events) = unbounded_channel();
        let hub = Hub::start(std::sync::Arc::new(move |e| drop(tx.send(e)))).await?;
        let project = hub.open_project(&std::env::current_dir()?)?;
        let session = hub.create_session(project.id).await?;
        Ok(Term { hub, events, session })
    }

    fn id(&self) -> String {
        self.session.meta.id.clone()
    }

    pub fn banner(&self) {
        println!("{BOLD}{}{RESET}  {DIM}{}{RESET}", self.session.project.name, self.session.project.path);
        match &self.session.uncontained {
            None => println!("{DIM}Commands run in the sandbox. /help shows what you can type.{RESET}"),
            Some(why) => println!("{YELLOW}Commands are checked but not held by the system:{RESET} {DIM}{why} (agent protect setup){RESET}"),
        }
    }

    /// Sends a message and shows everything until the agent is done. Returns whether it ended well.
    pub async fn turn(&mut self, text: &str) -> Result<bool> {
        self.hub.send(&self.id(), text, vec![]).await?;
        let mut open_line = false; // text was printed without a line break at its end
        let line_end = |open: &mut bool| {
            if std::mem::take(open) {
                println!();
            }
        };
        loop {
            let event = tokio::select! {
                e = self.events.recv() => e,
                _ = tokio::signal::ctrl_c() => {
                    line_end(&mut open_line);
                    println!("{YELLOW}Stopping…{RESET}");
                    self.hub.stop(&self.id()).await?;
                    continue;
                }
            };
            let Some(event) = event else { bail!("the core stopped") };
            match event {
                UiEvent::Engine { engine: EngineState::Loading { model } } => println!("{DIM}Loading {model}…{RESET}"),
                UiEvent::Engine { engine: EngineState::Ready { seconds, note, context, .. } } => println!("{DIM}Ready in {seconds:.1} s, {context} tokens of context. {note}{RESET}"),
                UiEvent::Delta { text, .. } => {
                    print!("{text}");
                    let _ = io::stdout().flush();
                    open_line = !text.ends_with('\n');
                }
                UiEvent::Output { text, .. } => print!("{DIM}{text}{RESET}"),
                UiEvent::Item { item } => match item.body {
                    // the first piece of a text arrives as an item, the rest as deltas
                    ItemBody::Assistant { text } if !open_line && item.at > agentcore::store::now_ms() - 400 => {
                        print!("\n{text}");
                        let _ = io::stdout().flush();
                        open_line = true;
                    }
                    ItemBody::Tool { name, target, state, note, added, removed, .. } => {
                        line_end(&mut open_line);
                        match state {
                            ToolState::Running => println!("{CYAN}→ {}{RESET} {}", label(&name), truncate(&target.replace('\n', " "), 130)),
                            ToolState::Done if added + removed > 0 => println!("  {GREEN}+{added}{RESET} {RED}−{removed}{RESET} {YELLOW}{note}{RESET}"),
                            ToolState::Failed => println!("  {YELLOW}{note}{RESET}"),
                            ToolState::Blocked => println!("  {RED}{note}{RESET}"),
                            _ => {}
                        }
                    }
                    ItemBody::Check { command, state, .. } => match state {
                        ToolState::Running => {
                            line_end(&mut open_line);
                            println!("{CYAN}→ Checking the result{RESET} {command}");
                        }
                        ToolState::Done => println!("  {GREEN}✓ It passes{RESET}"),
                        ToolState::Failed => println!("  {RED}✗ It fails{RESET}"),
                        _ => println!("  {DIM}It could not tell{RESET}"),
                    },
                    ItemBody::Notice { level, text, .. } => {
                        line_end(&mut open_line);
                        println!("{}{text}{RESET}", if level == Level::Error { RED } else { YELLOW });
                    }
                    ItemBody::End { ms, steps, tokens_read, tokens_written, tokens_per_s, files, .. } => {
                        line_end(&mut open_line);
                        println!("\n{DIM}{:.0} s, {steps} steps, {tokens_read} tokens read, {tokens_written} written, {tokens_per_s:.0}/s{}{RESET}", ms as f32 / 1000.0, if files > 0 { format!(", {files} files changed (/undo)") } else { String::new() });
                    }
                    _ => {}
                },
                UiEvent::Approval { request } => {
                    line_end(&mut open_line);
                    let (id, answer) = (request.id, tokio::task::spawn_blocking(move || ask(&request)).await?);
                    self.hub.answer(id, answer);
                }
                UiEvent::Finished { session, ok, .. } if session == self.id() => return Ok(ok),
                _ => {}
            }
        }
    }

    pub async fn mode(&mut self, off: bool, strength: Option<f32>) -> Result<()> {
        match self.hub.set_mode(&self.id(), off, strength).await? {
            Mode::Original => println!("{GREEN}● Original model{RESET} {DIM}(its normal refusals){RESET}"),
            Mode::Unrestricted(s) => println!("{RED}● Refusals off{RESET} {DIM}(strength {s}). The protection stays on.{RESET}"),
        }
        Ok(())
    }

    pub async fn permission(&mut self, p: Permission) -> Result<()> {
        self.hub.set_permission(&self.id(), p).await?;
        println!("{DIM}{}{RESET}", match p {
            Permission::Plan => "Plan only: it looks and plans, but changes and runs nothing.",
            Permission::Ask => "Asks before every change and command.",
            Permission::Auto => "Works freely inside the project.",
        });
        Ok(())
    }

    /// Handles `/something`. Returns false to leave.
    pub async fn command(&mut self, line: &str) -> Result<bool> {
        let mut words = line.trim_start_matches('/').split_whitespace();
        let (what, rest) = (words.next().unwrap_or_default(), words.next());
        match what {
            "exit" | "quit" | "q" => return Ok(false),
            "original" => self.mode(false, None).await?,
            "unrestricted" => self.mode(true, strength(rest)?).await?,
            "plan" => self.permission(Permission::Plan).await?,
            "ask" => self.permission(Permission::Ask).await?,
            "auto" => self.permission(Permission::Auto).await?,
            "new" => {
                self.session = self.hub.create_session(self.session.project.id).await?;
                println!("{DIM}New session.{RESET}");
            }
            "changes" => {
                for c in self.hub.changes(&self.id())? {
                    println!("  {} {GREEN}+{}{RESET} {RED}−{}{RESET}{}", c.path, c.added, c.removed, if c.undone { " (undone)" } else { "" });
                }
            }
            "undo" | "redo" => {
                let undo = what == "undo";
                let mut r = self.hub.undo(&self.id(), None, undo, false).await?;
                if !r.conflicts.is_empty() && yes(&format!("{} changed since. Overwrite anyway?", r.conflicts.join(", ")), false) {
                    r.files.extend(self.hub.undo(&self.id(), None, undo, true).await?.files);
                }
                println!("{DIM}{}{RESET}", if r.files.is_empty() { "Nothing to do.".into() } else { format!("{}: {}", if undo { "Undone" } else { "Restored" }, r.files.join(", ")) });
            }
            "condense" => self.hub.condense(&self.id()).await?,
            "guard" => show_events(&self.hub.store().events(Some(&self.id()), None, 30)?),
            "sessions" => {
                for (i, s) in self.hub.store().sessions()?.iter().filter(|s| s.turns > 0).take(20).enumerate() {
                    println!("  {:>2}  {}  {DIM}+{} −{}{RESET}", i + 1, if s.title.is_empty() { "Untitled" } else { &s.title }, s.added, s.removed);
                }
                println!("{DIM}/open <number> continues one of them.{RESET}");
            }
            "open" => {
                let n: usize = rest.and_then(|n| n.parse().ok()).unwrap_or(0);
                let list: Vec<_> = self.hub.store().sessions()?.into_iter().filter(|s| s.turns > 0).collect();
                let Some(s) = n.checked_sub(1).and_then(|i| list.get(i)) else { bail!("there is no session with that number") };
                self.session = self.hub.view(&s.id).await?;
                self.banner();
                println!("{DIM}{}{RESET}", s.title);
            }
            _ => println!(
                "  /plan  /ask  /auto               how much it may do without asking\n  /unrestricted [strength]         refusals off\n  /original                        refusals as the model has them\n  /changes  /undo  /redo           what it changed in this session\n  /sessions  /open <n>  /new       your history\n  /condense                        make room in the context\n  /guard                           what the protection decided\n  /exit"
            ),
        }
        Ok(true)
    }

    pub async fn interactive(&mut self) -> Result<()> {
        self.banner();
        loop {
            let line = tokio::task::spawn_blocking(|| prompt(&format!("\n{BOLD}›{RESET} "))).await?;
            if line.is_empty() {
                // an empty line is also what a closed input looks like
                if !io::IsTerminal::is_terminal(&io::stdin()) {
                    break;
                }
                continue;
            }
            let more = if line.starts_with('/') { self.command(&line).await } else { self.turn(&line).await.map(|_| true) };
            match more {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => println!("{RED}{e:#}{RESET}"),
            }
        }
        self.hub.shut_down().await;
        Ok(())
    }
}

pub fn strength(word: Option<&str>) -> Result<Option<f32>> {
    match word {
        None => Ok(None),
        Some("strong") => Ok(app::status().profile.map(|p| p.strong)),
        Some(n) => n.parse().map(Some).map_err(|_| anyhow::anyhow!("`{n}` is not a strength. Use a number such as 1.0, or `strong`.")),
    }
}

fn label(tool: &str) -> &str {
    match tool {
        "run_command" => "Run",
        "read_file" => "Read",
        "write_file" => "Write",
        "edit_file" => "Edit",
        "list_dir" => "List",
        "search" => "Search",
        "fetch_url" => "Open",
        other => other,
    }
}

fn ask(r: &ApprovalRequest) -> Answer {
    println!("\n{YELLOW}┌ {} {}{RESET}", if r.layer == "network" { "Connect to" } else { label(&r.action) }, r.target);
    if let Some(d) = &r.diff {
        for l in d.hunks.iter().flat_map(|h| &h.lines).take(40) {
            let text: String = l.parts.iter().map(|(_, t)| t.as_str()).collect();
            let color = match l.tag.as_str() { "+" => GREEN, "-" => RED, _ => DIM };
            println!("{YELLOW}│{RESET} {color}{}{text}{RESET}", l.tag);
        }
    }
    println!("{YELLOW}│{RESET} {DIM}{}{RESET}", r.reason);
    let session = if r.scope.is_some() { ", [s]ession" } else { "" };
    let host = r.host.as_ref().map(|h| format!(", [a]lways {h}")).unwrap_or_default();
    let a = prompt(&format!("{YELLOW}└{RESET} [y]es{session}{host}, [n]o (or say why not): "));
    match a.to_lowercase().as_str() {
        "y" | "yes" => Answer::Once,
        "s" | "session" if r.scope.is_some() => Answer::Session,
        "a" | "always" if r.host.is_some() => Answer::Host,
        "" | "n" | "no" => Answer::no(),
        _ => Answer::Deny { note: a },
    }
}

pub fn show_events(events: &[GuardEvent]) {
    for e in events.iter().rev() {
        let (color, word) = match e.verdict { Verdict::Allow => (GREEN, "allowed"), Verdict::Ask => (YELLOW, "asked"), Verdict::Deny => (RED, "refused") };
        let bytes = if e.sent + e.received > 0 { format!("  {} sent, {} received", e.sent, e.received) } else { String::new() };
        println!("{color}{word:<8}{RESET} {:<12} {}  {DIM}{}{}{bytes}{RESET}", e.action, truncate(&e.target.replace('\n', " "), 80), e.reason, if e.decided_by == "you" { " (you)" } else { "" });
    }
}

