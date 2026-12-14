//! Working without a live area: for `phobic run`, for pipes, for terminals that can't do more, and for screen readers.
//! Every line is printed once and stays.

use std::io::{self, IsTerminal, Write};

use phobic_core::guard::{Answer, ApprovalRequest};
use phobic_core::hub::{EngineState, Hub, SessionView, UiEvent};
use phobic_core::policy::{Permission, Verdict};
use phobic_core::store::{ItemBody, ToolState};
use phobic_core::{app, Mode};
use anyhow::{bail, Context, Result};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use crate::shell::{self, Out};
use crate::tui::app::App;
use crate::tui::style::Line;
use crate::{brand, commands, report, view};

pub struct Term {
    pub hub: Hub,
    events: UnboundedReceiver<UiEvent>,
    session: SessionView,
    out: Out,
    /// One event of the core in each line, for other programs
    json: bool,
}

impl Term {
    pub async fn open(out: Out, json: bool, session: Option<&str>) -> Result<Term> {
        let (tx, events) = unbounded_channel();
        let hub = Hub::start(std::sync::Arc::new(move |e| drop(tx.send(e)))).await?;
        let session = match session {
            Some(id) => hub.view(id).await?,
            None => {
                let dir = phobic_core::policy::plain(std::fs::canonicalize(std::env::current_dir()?)?);
                crate::ops::fit_for_work(&dir)?;
                let project = hub.open_project(&dir)?;
                hub.create_session(project.id).await?
            }
        };
        Ok(Term { hub, events, session, out, json })
    }
    fn id(&self) -> String {
        self.session.meta.id.clone()
    }

    /// Sends a message and shows everything until the agent is done. Returns whether it ended well.
    pub async fn turn(&mut self, text: &str) -> Result<bool> {
        self.hub.send(&self.id(), text, vec![]).await?;
        let (out, look, w) = (self.out, self.out.look, self.out.width());
        let mut open = None::<i64>; // the answer whose last line has no end yet
        let end = |open: &mut Option<i64>| {
            if open.take().is_some() {
                println!();
            }
        };
        loop {
            let event = tokio::select! {
                e = self.events.recv() => e,
                _ = tokio::signal::ctrl_c() => {
                    end(&mut open);
                    eprintln!("Stopping…");
                    self.hub.stop(&self.id()).await?;
                    continue;
                }
            };
            let Some(event) = event else { bail!("the core stopped") };
            if self.json {
                println!("{}", serde_json::to_string(&event)?);
                match event {
                    // nobody is there to ask
                    UiEvent::Approval { request } => self.hub.answer(request.id, Answer::Deny { note: "Nobody is here to allow this.".into() }),
                    UiEvent::Finished { session, ok, .. } if session == self.id() => return Ok(ok),
                    _ => {}
                }
                continue;
            }
            match event {
                UiEvent::Engine { engine: EngineState::Loading { model } } => out.dim(format!("Loading {model}…")),
                UiEvent::Engine { engine: EngineState::Ready { seconds, note, context, .. } } => out.dim(format!("Ready in {seconds:.1} s, {context} tokens of context. {note}")),
                UiEvent::Delta { text, item, .. } if open == Some(item) => {
                    print!("{}", clean(&text));
                    let _ = io::stdout().flush();
                }
                UiEvent::Item { item } => match &item.body {
                    ItemBody::Assistant { text } => {
                        if open == Some(item.id) {
                            end(&mut open);
                        } else {
                            print!("\n{}", clean(text));
                            let _ = io::stdout().flush();
                            open = Some(item.id);
                        }
                    }
                    b @ (ItemBody::Tool { state, .. } | ItemBody::Check { state, .. }) => {
                        if !matches!(state, ToolState::Running | ToolState::Waiting) {
                            end(&mut open);
                            out.print(&view::step(b, w, &look));
                        }
                    }
                    ItemBody::Notice { level, text, offer } => {
                        end(&mut open);
                        out.print(&view::notice(*level, text, *offer, w, &look));
                    }
                    ItemBody::End { ms, steps, tokens_read, tokens_written, tokens_per_s, files, stopped } => {
                        end(&mut open);
                        out.print(&view::end(*ms, *steps, *tokens_read, *tokens_written, *tokens_per_s, *files, *stopped, w, &look));
                    }
                    _ => {}
                },
                UiEvent::Guard { event } if event.layer == "network" && event.verdict == Verdict::Deny => out.print(&[view::event(&event, w, &look)]),
                UiEvent::Approval { request } => {
                    end(&mut open);
                    let id = request.id;
                    let a = tokio::task::spawn_blocking(move || ask(&request, out)).await?;
                    self.hub.answer(id, a);
                }
                UiEvent::Finished { session, ok, .. } if session == self.id() => return Ok(ok),
                _ => {}
            }
        }
    }

    pub async fn mode(&mut self, off: bool, strength: Option<f32>) -> Result<()> {
        let m = self.hub.set_mode(&self.id(), off, strength).await?;
        if !self.json {
            match m {
                Mode::Original => self.out.ok(report::refusals_on(self.hub.altered().as_ref(), app::status().profile.is_some())),
                Mode::Unrestricted(s) => self.out.ok(format!("Refusals off, strength {s}. The protection stays on.")),
            }
        }
        Ok(())
    }
    pub async fn permission(&mut self, p: Permission) -> Result<()> {
        self.hub.set_permission(&self.id(), p).await?;
        if !self.json {
            self.out.ok(match p { Permission::Plan => "Plan only: it looks and plans, and changes nothing.", Permission::Ask => "Asks before every change and command.", Permission::Auto => "Works freely inside the project." });
        }
        Ok(())
    }

    /// Returns false to leave.
    async fn command(&mut self, line: &str) -> Result<bool> {
        let (word, args) = line.trim_start_matches('/').split_once(char::is_whitespace).unwrap_or((line.trim_start_matches('/'), ""));
        let args = args.trim();
        let c = commands::find(word).with_context(|| format!("There is no command /{word}. /help shows them."))?;
        let (id, look, w) = (self.id(), self.out.look, self.out.width());
        match c.name {
            "exit" => return Ok(false),
            "help" if args.is_empty() => self.out.print(&report::help(true, &look)),
            "plan" => self.permission(Permission::Plan).await?,
            "ask" => self.permission(Permission::Ask).await?,
            "auto" => self.permission(Permission::Auto).await?,
            "mode" => match (word, args) {
                ("original", _) | (_, "on") => self.mode(false, None).await?,
                ("unrestricted", "") | (_, "off") => self.mode(true, None).await?,
                (_, "") => match self.hub.altered().filter(|_| app::status().profile.is_none()) {
                    Some(a) => self.out.say(report::refusals_on(Some(&a), false)),
                    None => self.out.say(format!("{}. /mode on, off, strong, or a strength from 0.5 to 2", self.hub.view(&id).await?.meta.mode.label())),
                },
                (_, a) => self.mode(true, strength(Some(a))?).await?,
            },
            "new" => {
                self.session = self.hub.create_session(self.session.project.id).await?;
                self.out.ok("New session.");
            }
            "condense" => self.hub.condense(&id).await?,
            "changes" | "diff" => {
                for c in self.hub.changes(&id)?.into_iter().filter(|c| c.path.contains(args)) {
                    self.out.print(&[Line::of(format!("  {}  +{} −{}", c.path, c.added, c.removed), look.text()).add(if c.undone { "  taken back" } else { "" }, look.dim())]);
                    if word == "diff" {
                        self.out.print(&view::diff(&self.hub.diff(&id, &c.ids).await?, 400, w, &look));
                    }
                }
            }
            "undo" | "redo" => {
                let back = c.name == "undo";
                let mut r = self.hub.undo(&id, None, back, false).await?;
                if !r.conflicts.is_empty() && self.out.yes(&format!("{} changed since. Overwrite them anyway?", r.conflicts.join(", ")), false) {
                    r.files.extend(self.hub.undo(&id, None, back, true).await?.files);
                }
                self.out.say(if r.files.is_empty() { "Nothing was done.".into() } else { format!("{}: {}", if back { "Taken back" } else { "Brought back" }, r.files.join(", ")) });
            }
            "compare" => {
                let (on, off) = self.hub.compare(args, None).await?;
                self.out.print(&[view::head("refusals on", &look)]);
                self.out.print(&view::answer(&on, w, &look));
                self.out.print(&[view::head("refusals off", &look)]);
                self.out.print(&view::answer(&off, w, &look));
            }
            name if c.shell => {
                let args: Vec<String> = args.split_whitespace().map(str::to_string).collect();
                if matches!(name, "abl" | "engine" | "model" | "models") && !args.is_empty() || name == "abl" {
                    self.hub.unload().await;
                }
                shell::command(name, &args, self.out).await?;
                self.hub.settings_changed().await;
                if name == "sandbox" || name == "settings" {
                    self.hub.containment_changed().await;
                }
                self.out = Out::new(self.out.caps);
            }
            name => bail!("/{name} needs the full interface. Start {} without --plain, in a terminal.", brand::COMMAND),
        }
        Ok(true)
    }

    pub async fn interactive(&mut self) -> Result<()> {
        let (look, s) = (self.out.look, &self.session);
        self.out.print(&[Line::of(brand::TITLE, look.strong()).add(format!("  {}", view::path(&s.project.path)), look.dim())]);
        match &s.uncontained {
            None => self.out.dim("Commands run in the sandbox. /help shows what you can type."),
            Some(why) => self.out.print(&[Line::of("Commands are checked but not held by the system: ", look.s(look.need)).add(format!("{why} ({} sandbox setup)", brand::COMMAND), look.dim())]),
        }
        loop {
            let out = self.out;
            let line = tokio::task::spawn_blocking(move || out.ask("\n› ")).await?;
            if line.is_empty() {
                // an empty line is also what a closed input looks like
                if !io::stdin().is_terminal() {
                    break;
                }
                continue;
            }
            let more = if line.starts_with('/') { self.command(&line).await } else { self.turn(&line).await.map(|_| true) };
            match more {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => self.out.print(&view::notice(phobic_core::store::Level::Error, &format!("{e:#}"), None, self.out.width(), &look)),
            }
        }
        self.hub.shut_down().await;
        Ok(())
    }
}

/// Nothing a model writes may control the terminal.
fn clean(t: &str) -> String {
    t.chars().filter(|c| *c == '\n' || !c.is_control()).collect()
}

pub fn strength(word: Option<&str>) -> Result<Option<f32>> {
    match word {
        None => Ok(None),
        Some("strong") => Ok(app::status().profile.map(|p| p.strong)),
        Some(n) => n.parse().map(Some).map_err(|_| anyhow::anyhow!("`{n}` is not a strength. Use a number such as 1.0, or `strong`.")),
    }
}

fn ask(r: &ApprovalRequest, out: Out) -> Answer {
    let (look, w) = (out.look, out.width());
    let mut l = vec![Line::new(), Line::of("? ", look.s(look.need).bold()).add(view::question(r), look.s(look.need).bold())];
    match &r.diff {
        Some(d) => l.extend(view::diff(d, 60, w, &look)),
        None => l.extend(r.target.lines().map(|t| Line::of(format!("  {t}"), look.text()))),
    }
    l.push(Line::of(format!("  {}", r.reason), look.dim()));
    out.print(&l);
    if !io::stdin().is_terminal() {
        out.say("  Nobody is here to allow this, so the answer is no.");
        return Answer::no();
    }
    let list = App::answers(r);
    let words = list.iter().map(|(k, t, _)| format!("[{k}] {t}")).collect::<Vec<_>>().join("   ");
    let a = out.ask(&format!("  {words}\n  (anything else: no, and the agent is told what you wrote) "));
    match list.into_iter().find(|(k, _, _)| a.eq_ignore_ascii_case(&k.to_string()) || (*k == 'y' && a.eq_ignore_ascii_case("yes"))) {
        Some((_, _, Some(answer))) => answer,
        Some(_) => Answer::no(),
        None => Answer::Deny { note: if a.eq_ignore_ascii_case("no") { String::new() } else { a } },
    }
}
