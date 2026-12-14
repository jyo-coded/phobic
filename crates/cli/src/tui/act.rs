//! What the commands do inside a session.

use std::time::Instant;

use agentcore::hub::{EngineState, SessionView};
use agentcore::hw::Hardware;
use agentcore::library::{self, LibraryModel};
use agentcore::policy::Permission;
use agentcore::refusals::Altered;
use agentcore::settings::Settings;
use agentcore::store::{ItemBody, Level, ProjectSettings, SessionMeta};
use agentcore::{app as core_app, sandbox, studio, Mode};
use anyhow::{Context, Result};

use super::app::{App, Hint, Job};
use super::draw::Reader;
use super::menu::{Form, Menu, Press, Row, Then};
use super::mind::Mood;
use super::style::{Line, Style};
use super::themes;
use crate::settings::{self as table, Kind};
use crate::ops::{self, From, Target, Wish};
use crate::{commands, report, view};

/// What the text typed so far could become.
pub fn hints(a: &App, text: &str) -> Vec<Hint> {
    let Some(rest) = text.strip_prefix('/') else { return vec![] };
    let Some((word, args)) = rest.split_once(' ') else {
        if rest.contains('/') {
            return vec![];
        }
        return commands::matching(rest).into_iter().map(|c| Hint { put: format!("/{}{}", c.name, if c.args.is_empty() { "" } else { " " }), name: format!("/{} {}", c.name, c.args), about: c.about.into(), whole: !c.args.contains('<') }).collect();
    };
    let Some(c) = commands::find(word) else { return vec![] };
    let hint = |put: &str, about: String| Hint { put: put.into(), name: put.into(), about, whole: true };
    let parts: Vec<&str> = args.split(' ').collect();
    let (first, low) = (parts.len() == 1, parts.last().unwrap_or(&"").to_lowercase());
    let mut all: Vec<Hint> = match c.name {
        "theme" if first => themes::all().iter().map(|t| hint(&t.name, if t.light { "light".into() } else { String::new() })).collect(),
        "help" if first => commands::ALL.iter().map(|c| hint(c.name, c.about.into())).collect(),
        "settings" if first => table::ALL.iter().filter(|e| !e.desktop).map(|e| Hint { put: format!("{} ", e.key), name: e.key.into(), about: format!("{}  {}", table::shown(&a.settings, e), e.name), whole: false }).collect(),
        "settings" if parts.len() == 2 => match table::find(parts[0]).map(|e| &e.kind) {
            Some(Kind::Switch) => vec![hint("on", String::new()), hint("off", String::new())],
            Some(Kind::Choice(l)) => l.iter().map(|(k, n)| hint(k, n.to_string())).collect(),
            _ => vec![],
        },
        _ if first => c.words.iter().map(|w| Hint { whole: !matches!(*w, "allow" | "block" | "forget" | "search" | "install" | "add" | "import" | "size" | "hold") && !(c.name == "models" && *w == "remove"), put: format!("{w} "), name: w.to_string(), about: String::new() }).collect(),
        _ => vec![],
    };
    all.retain(|h| h.name.to_lowercase().starts_with(&low) && h.put.trim_end() != low);
    all
}

/// `word` is what was really typed: some names say more than the command, such as /unrestricted.
pub fn run(a: &mut App, name: &str, word: &str, args: &str) {
    let w = a.width();
    let look = a.look;
    match name {
        "help" => {
            let l = match commands::find(args).filter(|_| !args.is_empty()) {
                Some(c) => report::help_for(c, &look),
                None if args.is_empty() => report::help(true, &look),
                None => vec![Line::of(format!("There is no command {args}."), look.s(look.need))],
            };
            show(a, l);
        }
        "exit" => a.quit(),
        "new" => new(a),
        "sessions" => sessions(a, args),
        "search" => search(a, args),
        "rename" => {
            let title = args.to_string();
            match title.is_empty() {
                true => a.toast("/rename <title>"),
                false => change(a, move |m| (m.title, m.titled_by_user) = (title.clone(), true), "Renamed."),
            }
        }
        "project" => project(a, args),
        "condense" => match &a.session {
            None => a.toast("There is nothing to condense yet."),
            Some(_) => a.with_session(|a, hub, id| drop(a.attempt(async move { hub.condense(&id).await }, |_, _| {}))),
        },
        "read" => read(a),
        "copy" => copy(a),
        "changes" | "diff" if args.is_empty() && name == "changes" => changes(a),
        "diff" | "changes" => diff(a, args),
        "undo" => undo(a, args, true),
        "redo" => undo(a, args, false),
        "rewind" => rewind(a),
        "plan" => set_permission(a, Permission::Plan),
        "ask" => set_permission(a, Permission::Ask),
        "auto" => set_permission(a, Permission::Auto),
        "mode" => {
            let arg = match (word.to_lowercase().as_str(), args) { ("unrestricted", "") => "off", ("original", _) => "on", _ => args };
            mode(a, arg)
        }
        "model" => model(a, args),
        "models" => models(a, args),
        "abl" => abl(a, args),
        "compare" => compare(a, args),
        "engine" => engine(a, args),
        "hardware" => {
            a.toast("Looking at the hardware…");
            a.attempt(ops::hardware(), |a, hw| {
                a.toast = None;
                let l = report::hardware(&hw, &a.engine, &a.look);
                show(a, l);
            });
        }
        "status" => {
            let l = report::status(Some(&a.engine), &look);
            show(a, l);
        }
        "policy" => {
            let l = report::policy(&look);
            show(a, l);
        }
        "proxy" => proxy(a, args),
        "guard" => {
            let show_ = report::Show::named(args);
            let id = a.session.as_ref().map(|s| s.meta.id.clone()).filter(|_| args.is_empty());
            a.with_hub(move |a, hub| match hub.store().events(id.as_deref(), None, 200) {
                Ok(list) => {
                    let l = report::events(&list, show_, w, &a.look);
                    show(a, l);
                }
                Err(e) => a.error(&e),
            });
        }
        "sandbox" => hold(a, args),
        "theme" => theme(a, args),
        "eye" => eye(a, args),
        "settings" => settings(a, args),
        _ => {}
    }
}

fn show(a: &mut App, mut l: Vec<Line>) {
    let w = a.screen.room();
    l.insert(0, Line::new());
    if l.last().is_some_and(|l| !l.0.is_empty()) {
        l.push(Line::new());
    }
    a.say(l.iter().flat_map(|l| l.wrap_in(w)).collect());
}
fn note(a: &mut App, text: impl Into<String>) {
    let l = Line::of("· ", a.look.dim()).add(text, a.look.quiet());
    a.say(l.wrap(a.width(), 2));
}
fn warn(a: &mut App, text: &str) {
    let l = view::notice(Level::Warning, text, None, a.width(), &a.look);
    a.say(l);
}

// -------------------------------------------------------------------- sessions

pub fn new(a: &mut App) {
    if a.busy() {
        return a.toast("Stop the agent first (Esc).");
    }
    (a.session, a.mode, a.permission) = (None, Mode::Original, a.settings.permission);
    (a.last_output, a.last_answer, a.echo, a.speed) = (None, String::new(), String::new(), 0.0);
    let look = a.look;
    a.say(vec![Line::new(), Line::of("── ", look.s(look.line)).add("new session ", look.s(look.accent).bold()).add("─".repeat(a.width().saturating_sub(16)), look.s(look.line))]);
    sweep(a);
    let now = a.now();
    a.mind.view(false, now);
}
fn sweep(a: &mut App) {
    if a.settings.effects.zap && a.moves() {
        a.zap = Some(Instant::now());
    }
}

/// Continues a session: what was said is printed again, and then `message` is sent.
pub fn open_session(a: &mut App, id: String, message: Option<String>) {
    if a.busy() {
        return a.toast("Stop the agent first (Esc).");
    }
    a.with_hub(move |a, hub| {
        a.attempt(async move { hub.view(&id).await }, move |a, v| {
            print_session(a, &v);
            let (off, now) = (v.meta.mode.is_unrestricted() && a.switchable, a.now());
            a.dir = v.project.path.clone().into();
            a.enter(v);
            a.mind.view(off, now);
            sweep(a);
            if let Some(m) = message {
                a.submit(m);
            }
        });
    });
}
fn print_session(a: &mut App, v: &SessionView) {
    const TURNS: u32 = 6;
    let (w, look) = (a.width(), a.look);
    let first = v.meta.turns.saturating_sub(TURNS) + 1;
    let mut out = vec![Line::new(), Line::of("── ", look.s(look.line)).add(format!("{} ", v.meta.title), look.s(look.accent).bold()).add(format!("{}  {} ago", view::path(&v.project.path), view::ago(v.meta.updated)), look.dim())];
    if first > 1 {
        out.push(Line::of(format!("   {} before this are not shown", view::many(first as usize - 1, "message")), look.dim()));
    }
    for i in v.items.iter().filter(|i| i.turn >= first) {
        out.extend(view::item(i, w, &look));
        if let ItemBody::Assistant { text } = &i.body {
            a.last_answer = text.clone();
        }
    }
    a.eye.feed(&a.last_answer);
    a.say(out.into_iter().map(|l| l.cut(a.screen.room())).collect());
}

fn session_rows(list: &[SessionMeta], projects: &[agentcore::store::Project], here: i64, now: Option<&str>) -> Vec<Row> {
    let row = |s: &SessionMeta| {
        let p = projects.iter().find(|p| p.id == s.project).map(|p| p.name.clone()).unwrap_or_default();
        let mut about = vec![format!("{} ago", view::ago(s.updated)), view::many(s.turns as usize, "message")];
        if s.added + s.removed > 0 {
            about.push(format!("+{} −{}", s.added, s.removed));
        }
        if s.project != here {
            about.insert(0, p);
        }
        Row::new(s.id.clone(), view::flat(if s.title.is_empty() { "Untitled" } else { &s.title }, 60)).value(if s.pinned { "pinned" } else { "" }).about(about.join(" · ")).on(Some(s.id.as_str()) == now)
    };
    let mut out = vec![];
    for (title, some) in [("This folder", list.iter().filter(|s| s.project == here && !s.archived).collect::<Vec<_>>()), ("Other folders", list.iter().filter(|s| s.project != here && !s.archived).collect()), ("Archived", list.iter().filter(|s| s.archived).collect())] {
        if !some.is_empty() {
            out.push(Row::head(title));
            out.extend(some.into_iter().map(row));
        }
    }
    out
}

pub fn sessions(a: &mut App, words: &str) {
    if !words.is_empty() {
        return search(a, words);
    }
    // your sessions can be opened from anywhere, also from a folder that is no project
    a.with_hub(|a, hub| {
        let get = || -> Result<(Vec<SessionMeta>, Vec<agentcore::store::Project>)> { Ok((hub.store().sessions()?.into_iter().filter(|s| s.turns > 0).collect(), hub.store().projects()?)) };
        let (list, projects) = match get() {
            Ok(x) => x,
            Err(e) => return a.error(&e),
        };
        if list.is_empty() {
            return a.toast("No sessions yet. Your first message starts one.");
        }
        let now = a.session.as_ref().map(|s| s.meta.id.clone());
        let dir = a.dir.display().to_string();
        let here = projects.iter().find(|p| p.path.eq_ignore_ascii_case(&dir)).map(|p| p.id).unwrap_or(-1);
        let rows = session_rows(&list, &projects, here, now.as_deref());
        a.menu = Some(
            Menu::new("Sessions", rows, move |a, r, press| match press {
                Press::Enter => {
                    open_session(a, r.id.clone(), None);
                    Then::Close
                }
                Press::Next => {
                    if let Some(s) = list.iter().find(|s| s.id == r.id) {
                        session_menu(a, s.clone());
                    }
                    Then::Close
                }
                _ => Then::Stay,
            })
            .filter()
            .keys("Enter open · → rename, pin, archive, delete · Esc close"),
        );
    });
}
fn session_menu(a: &mut App, s: SessionMeta) {
    let rows = vec![Row::new("open", "Open"), Row::new("rename", "Rename"), Row::new("pin", if s.pinned { "Unpin" } else { "Pin to the top" }), Row::new("archive", if s.archived { "Move back to the list" } else { "Archive" }), Row::new("delete", "Delete…")];
    let title = view::flat(&s.title, 60);
    a.menu = Some(Menu::new(title.clone(), rows, move |a, r, press| {
        if press != Press::Enter {
            return Then::Stay;
        }
        let (id, pinned, archived) = (s.id.clone(), s.pinned, s.archived);
        match r.id.as_str() {
            "open" => open_session(a, id, None),
            "rename" => {
                a.form = Some(Form::new("New title", &s.title, "title", move |a, t| {
                    if !t.is_empty() {
                        update(a, id, move |m| (m.title, m.titled_by_user) = (t.clone(), true));
                    }
                }))
            }
            "pin" => update(a, id, move |m| m.pinned = !pinned),
            "archive" => update(a, id, move |m| m.archived = !archived),
            _ => {
                let about = vec![Line::of(format!("  “{title}” and the saved versions of the files it changed are removed for good. The files themselves stay as they are."), a.look.quiet())];
                a.confirm("Delete this session?", about, "Yes, delete it", move |a| {
                    a.with_hub(move |a, hub| {
                        a.attempt(async move { hub.delete_session(&id).await }, |a, _| {
                            a.toast("Deleted.");
                            sessions(a, "");
                        });
                    });
                });
            }
        }
        Then::Close
    }));
}
fn update(a: &mut App, id: String, f: impl FnOnce(&mut SessionMeta) + Send + 'static) {
    a.with_hub(move |a, hub| drop(a.attempt(async move { hub.update_session(&id, f).await }, |a, _| sessions(a, ""))));
}
fn change(a: &mut App, f: impl FnOnce(&mut SessionMeta) + Send + 'static, said: &'static str) {
    if a.session.is_none() {
        return a.toast("There is no session yet: your first message starts one.");
    }
    a.with_session(move |a, hub, id| drop(a.attempt(async move { hub.update_session(&id, f).await }, move |a, _| a.toast(said))));
}

fn search(a: &mut App, words: &str) {
    if words.is_empty() {
        return a.toast("/search <words>");
    }
    let words = words.to_string();
    a.with_hub(move |a, hub| match hub.store().search(&words, 30) {
        Err(e) => a.error(&e),
        Ok(hits) if hits.is_empty() => a.toast(format!("Nothing found for “{words}”.")),
        Ok(hits) => {
            let clean = |t: &str| view::flat(&t.chars().filter(|c| !c.is_control()).collect::<String>(), 90);
            let rows = hits.iter().map(|h| Row::new(h.session.clone(), clean(&h.title)).about(format!("{}  {} ago", clean(&h.snippet), view::ago(h.at)))).collect();
            a.menu = Some(Menu::new(format!("Found: {words}"), rows, |a, r, p| {
                if p == Press::Enter {
                    open_session(a, r.id.clone(), None);
                    return Then::Close;
                }
                Then::Stay
            }));
        }
    });
}

fn project(a: &mut App, args: &str) {
    let (first, rest) = args.split_once(' ').unwrap_or((args, ""));
    let save = |a: &mut App, f: Box<dyn Fn(&mut ProjectSettings) + Send>, said: String| {
        a.with_project(move |a, hub, mut p| {
            f(&mut p.settings);
            a.project = Some(p.clone());
            a.attempt(async move { hub.update_project(p).await }, move |a, _| a.toast(said));
        })
    };
    match first {
        "check" => {
            let c = rest.trim().to_string();
            let said = if c.is_empty() { "The check command is detected again.".into() } else { format!("Checked with: {c}") };
            save(a, Box::new(move |s| s.check_command = c.clone()), said)
        }
        "local" => {
            let on = rest.trim() != "off";
            save(a, Box::new(move |s| s.allow_local = on), format!("Commands {} reach programs on this computer.", if on { "may" } else { "may not" }))
        }
        "" => a.with_project(|a, hub, p| {
            let list = match hub.store().projects() {
                Ok(l) => l,
                Err(e) => return a.error(&e),
            };
            let check = a.session.as_ref().and_then(|s| s.check.clone());
            let shown = if p.settings.check_command.is_empty() { check.map(|c| format!("{c} (detected)")).unwrap_or_else(|| "none detected".into()) } else { p.settings.check_command.clone() };
            let mut rows = vec![Row::head(&format!("{}  {}", p.name, view::path(&p.path))), Row::new("check", "Check command").value(shown).about("run before the agent says it is done"), Row::new("local", "Reach programs on this computer").value(if p.settings.allow_local { "on" } else { "off" }).about("servers, databases: for this project's commands"), Row::head("Other folders")];
            rows.extend(list.into_iter().filter(|x| x.id != p.id && x.exists).map(|x| Row::new(x.path.clone(), x.name.clone()).about(view::path(&x.path))));
            let local = p.settings.allow_local;
            a.menu = Some(Menu::new("Project", rows, move |a, r, press| {
                if press == Press::Look {
                    return Then::Stay;
                }
                match r.id.as_str() {
                    "check" => {
                        a.form = Some(Form::new("Check command", &p.settings.check_command, "empty: detected", |a, t| project(a, &format!("check {t}"))));
                    }
                    "local" => project(a, if local { "local off" } else { "local on" }),
                    path if press == Press::Enter => go_to(a, path),
                    _ => return Then::Stay,
                }
                Then::Close
            }));
        }),
        _ => go_to(a, args),
    }
}
fn go_to(a: &mut App, folder: &str) {
    if a.busy() {
        return a.toast("Stop the agent first (Esc).");
    }
    let dir = a.dir.join(folder.trim().trim_matches('"'));
    match std::fs::canonicalize(&dir) {
        Ok(d) if d.is_dir() => {
            a.dir = agentcore::policy::plain(d);
            a.project = None;
            new(a);
            let p = view::path(&a.dir.display().to_string());
            note(a, format!("Working in {p}"));
        }
        _ => a.toast(format!("{} is not a folder.", dir.display())),
    }
}

// -------------------------------------------------------------------- the conversation

fn read(a: &mut App) {
    if a.last_answer.trim().is_empty() {
        return a.toast("There is no answer to read yet.");
    }
    if a.mind.still {
        return a.toast("Nothing moves here, so there is nothing to see: /settings low-motion off");
    }
    a.reader = Some(Reader::new(&a.last_answer, a.width(), &a.look));
    a.mind.along = true;
    a.eye.feed(&a.last_answer.clone());
    a.toast("Esc stops it.");
}

fn copy(a: &mut App) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    if a.last_answer.is_empty() {
        return a.toast("There is no answer to copy yet.");
    }
    let text = a.last_answer.clone();
    let give = |mut c: Command, data: Vec<u8>| -> std::io::Result<()> {
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
        child.stdin.take().unwrap().write_all(&data)?;
        child.wait().map(drop)
    };
    let done = if cfg!(windows) {
        let data = std::iter::once(0xfeffu16).chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        give(Command::new("clip.exe"), data)
    } else if cfg!(target_os = "macos") {
        give(Command::new("pbcopy"), text.into_bytes())
    } else {
        let mut x = Command::new("xclip");
        x.args(["-selection", "clipboard"]);
        give(Command::new("wl-copy"), text.clone().into_bytes()).or_else(|_| give(x, text.into_bytes()))
    };
    a.toast(if done.is_ok() { "Copied." } else { "This system has no clipboard program." });
}

pub fn whole_output(a: &mut App) {
    let Some((name, text)) = a.last_output.clone() else { return a.toast("No step has had any output yet.") };
    let look = a.look;
    let mut l = vec![Line::of("── ", look.s(look.line)).add(view::flat(&name, 100), look.s(look.accent))];
    l.extend(text.lines().flat_map(|t| Line::of(t, look.quiet()).wrap(a.screen.room(), 0)));
    show(a, l);
}

fn changes(a: &mut App) {
    if a.session.is_none() {
        return a.toast("Nothing changed yet.");
    }
    a.with_session(|a, hub, id| match hub.changes(&id) {
        Err(e) => a.error(&e),
        Ok(list) if list.is_empty() => a.toast("This session changed nothing."),
        Ok(list) => {
            let rows = list.iter().map(|c| Row::new(c.path.clone(), c.path.clone()).value(format!("+{} −{}", c.added, c.removed)).about(if c.undone { "taken back" } else { "" })).collect();
            a.menu = Some(
                Menu::new(format!("{} changed", view::many(list.len(), "file")), rows, |a, r, p| {
                    match p {
                        Press::Enter => diff(a, &r.id),
                        Press::Next => undo(a, &r.id, true),
                        _ => return Then::Stay,
                    }
                    Then::Close
                })
                .keys("Enter show the change · → take it back · Esc close"),
            );
        }
    });
}
fn diff(a: &mut App, file: &str) {
    if a.session.is_none() {
        return a.toast("Nothing changed yet.");
    }
    let file = file.to_string();
    a.with_session(move |a, hub, id| {
        let work = async move {
            let mut out = vec![];
            for c in hub.changes(&id)?.into_iter().filter(|c| file.is_empty() || c.path.to_lowercase().contains(&file.to_lowercase())) {
                out.push((c.path.clone(), c.undone, hub.diff(&id, &c.ids).await?));
            }
            Ok(out)
        };
        a.attempt(work, |a, list: Vec<(String, bool, agentcore::changes::Diff)>| {
            if list.is_empty() {
                return a.toast("No change fits.");
            }
            let (w, look) = (a.screen.room(), a.look);
            let mut l = vec![];
            for (path, undone, d) in list {
                l.push(Line::of(path, look.strong()).add(format!("  +{}", d.added), look.s(look.ok)).add(format!(" −{}", d.removed), look.s(look.bad)).add(if undone { "  taken back" } else { "" }, look.dim()));
                l.extend(view::diff(&d, 400, w, &look));
            }
            show(a, l);
        });
    });
}

fn undo(a: &mut App, file: &str, back: bool) {
    if a.session.is_none() {
        return a.toast("Nothing changed yet.");
    }
    let file = file.to_string();
    a.with_session(move |a, hub, id| {
        let paths = if file.is_empty() {
            None
        } else {
            match hub.changes(&id) {
                Ok(l) => {
                    let some: Vec<String> = l.into_iter().map(|c| c.path).filter(|p| p.to_lowercase().contains(&file.to_lowercase())).collect();
                    if some.is_empty() {
                        return a.toast(format!("This session didn't change `{file}`."));
                    }
                    Some(some)
                }
                Err(e) => return a.error(&e),
            }
        };
        do_undo(a, paths, back, false);
    });
}
fn do_undo(a: &mut App, paths: Option<Vec<String>>, back: bool, force: bool) {
    a.with_session(move |a, hub, id| {
        let p = paths.clone();
        a.attempt(async move { hub.undo(&id, p, back, force).await }, move |a, r| {
            if !r.files.is_empty() {
                note(a, format!("{}: {}", if back { "Taken back" } else { "Brought back" }, r.files.join(", ")));
                let now = a.now();
                a.mind.show(Mood::Undone, now);
            } else if r.conflicts.is_empty() {
                a.toast("There is nothing to do.");
            }
            if !r.conflicts.is_empty() {
                let about = vec![Line::of(format!("  {}", r.conflicts.join(", ")), a.look.text()), Line::of("  Someone else changed these files since. Going on would lose those edits.", a.look.s(a.look.need))];
                a.confirm("Overwrite newer edits?", about, "Yes, overwrite them", move |a| do_undo(a, paths, back, true));
            }
        });
    });
}

pub fn rewind(a: &mut App) {
    if a.session.is_none() {
        return a.toast("There is nothing to go back to yet.");
    }
    a.with_session(|a, hub, id| {
        let items = match hub.store().items(&id) {
            Ok(i) => i,
            Err(e) => return a.error(&e),
        };
        let rows: Vec<Row> = items.iter().filter_map(|i| if let ItemBody::User { text, .. } = &i.body { Some(Row::new(i.turn.to_string(), view::flat(text, 90)).about(format!("{} ago", view::ago(i.at)))) } else { None }).collect();
        if rows.is_empty() {
            return a.toast("There is nothing to go back to yet.");
        }
        let last = rows.len() - 1;
        let mut m = Menu::new("Go back to before…", rows, |a, r, p| {
            if p != Press::Enter {
                return Then::Stay;
            }
            let turn: u32 = r.id.parse().unwrap_or(0);
            let rows = vec![Row::new("talk", "Only the conversation").about("files stay as they are now"), Row::new("files", "The conversation and the files").about("everything changed since then is taken back")];
            a.menu = Some(Menu::new(format!("Back to before “{}”", view::flat(&r.name, 40)), rows, move |a, r, p| {
                if p != Press::Enter {
                    return Then::Stay;
                }
                go_back(a, turn, r.id == "files", false);
                Then::Close
            }));
            Then::Close
        });
        m.at = last;
        a.menu = Some(m);
    });
}
fn go_back(a: &mut App, turn: u32, files: bool, force: bool) {
    a.with_session(move |a, hub, id| {
        a.attempt(async move { hub.rewind(&id, turn, files, force).await }, move |a, (text, r)| {
            if !r.conflicts.is_empty() {
                let about = vec![Line::of(format!("  {}", r.conflicts.join(", ")), a.look.text()), Line::of("  Someone else changed these files since. Going on would lose those edits.", a.look.s(a.look.need))];
                return a.confirm("Overwrite newer edits?", about, "Yes, overwrite them", move |a| go_back(a, turn, files, true));
            }
            note(a, if r.files.is_empty() { "Went back. Your message is in the prompt again.".into() } else { format!("Went back, also with: {}", r.files.join(", ")) });
            a.input.set(&text);
        });
    });
}

// -------------------------------------------------------------------- how it works

pub fn set_permission(a: &mut App, p: Permission) {
    a.permission = p;
    a.toast(match p { Permission::Auto => "Works freely inside the project.", Permission::Ask => "Asks before every change and command.", Permission::Plan => "Plan only: it looks and plans, and changes nothing." });
    if a.session.is_some() {
        a.with_session(move |a, hub, id| drop(a.attempt(async move { hub.set_permission(&id, p).await }, |_, _| {})));
    }
}

/// The refusal switch. Without a session yet, it is checked now and used for the next one.
pub fn set_mode(a: &mut App, off: bool, strength: Option<f32>) {
    let said = move |a: &mut App, m: Mode| {
        a.mode = m;
        match m {
            Mode::Original => note(a, report::refusals_on(a.altered.as_ref(), core_app::status().profile.is_some())),
            Mode::Unrestricted(s) => note(a, format!("Refusals off, strength {s}. The guard, the sandbox and the proxy work as before.")),
        }
    };
    if a.session.is_some() {
        return a.with_session(move |a, hub, id| drop(a.attempt(async move { hub.set_mode(&id, off, strength).await }, said)));
    }
    let now = a.now();
    if !off {
        if a.altered.is_none() {
            a.mind.show(Mood::Locked, now);
        }
        return said(a, Mode::Original);
    }
    let check = move || -> Result<Mode> {
        let st = core_app::status();
        if !Settings::load().engine_url.trim().is_empty() {
            anyhow::bail!("The refusal switch needs the built-in engine. An external engine is connected.");
        }
        let p = st.profile.with_context(|| match &st.altered {
            Some(a) => format!("There is nothing to switch. {}", a.about),
            None => "The switch needs an abliteration file, and this model has none yet. /abl builds or finds one.".into(),
        })?;
        Ok(Mode::Unrestricted((strength.unwrap_or(p.recommended).clamp(0.125, 2.0) * 8.0).round() / 8.0))
    };
    match check() {
        Ok(m) => {
            a.mind.show(Mood::Unlocked, now);
            said(a, m)
        }
        Err(e) => a.error(&e),
    }
}

fn mode(a: &mut App, arg: &str) {
    let profile = core_app::status().profile;
    // whatever was asked for, there is nothing to switch
    if let (None, Some(x)) = (&profile, a.altered.clone()) {
        return nothing_to_switch(a, x, !a.settings.engine_url.is_empty());
    }
    match arg {
        "on" => set_mode(a, false, None),
        "off" => set_mode(a, true, None),
        "strong" => set_mode(a, true, profile.map(|p| p.strong)),
        "" => {
            let Some(p) = profile else {
                let external = !a.settings.engine_url.is_empty();
                return warn(a, if external { "An external engine is connected. The refusal switch needs the built-in one: /engine built-in" } else { "The switch needs an abliteration file, and this model has none yet. /abl builds or finds one; the model itself is never changed." });
            };
            let now = a.off();
            let mut rows = vec![Row::new("on", "Refusals on").about(if a.altered.is_some() { "the model as you downloaded it" } else { "the model as its makers released it" }).on(now.is_none()), Row::new("off", "Refusals off").value(format!("{}", p.recommended)).about("answers directly. The protection stays on").on(now == Some(p.recommended))];
            if p.strong != p.recommended {
                rows.push(Row::new("strong", "Off, stronger").value(format!("{}", p.strong)).about("for when it still declines. A little less precise").on(now == Some(p.strong)));
            }
            rows.push(Row::new("card", "What was measured").about("refusals and drift for each strength"));
            a.menu = Some(Menu::new("Refusals, for this session", rows, move |a, r, press| {
                if press != Press::Enter {
                    return Then::Stay;
                }
                if r.id == "card" {
                    let mut l = vec![view::head(&format!("Abliteration file of {}", a.model), &a.look)];
                    l.extend(report::profile(&p, None, &a.look));
                    show(a, l);
                } else {
                    mode(a, &r.id);
                }
                Then::Close
            }));
        }
        n => match n.parse::<f32>() {
            Ok(s) if (0.125..=2.0).contains(&s) => set_mode(a, true, Some(s)),
            _ => a.toast("/mode on, off, strong, or a strength from 0.5 to 2"),
        },
    }
}

/// A model that came without its refusals: says so, and what can be done.
fn nothing_to_switch(a: &mut App, x: Altered, external: bool) {
    let about = vec![Line::of(format!("  {}", x.about), a.look.text())];
    if external {
        let mut l = vec![view::head(&x.label, &a.look)];
        l.extend(about);
        return show(a, l);
    }
    let some = x.refuses.is_some_and(|r| r > agentcore::refusals::HARDLY);
    let mut rows = vec![Row::new("test", if x.refuses.is_some() { "Test again how often it refuses" } else { "Test how often it refuses" }).about("about a minute")];
    if x.declared {
        rows.insert(0, Row::new("original", "Get the original").about(x.original.unwrap_or_else(|| "looks up what it was made from".into())));
    }
    if some {
        rows.push(Row::new("abl", "Take out the rest").about("with an abliteration file; what is left can then be switched"));
    }
    a.menu = Some(Menu::new(x.label, rows, |a, r, p| {
        if p != Press::Enter {
            return Then::Stay;
        }
        match r.id.as_str() {
            "original" => original(a, ""),
            "test" => abl(a, "test"),
            _ => abl(a, ""),
        }
        Then::Close
    }).about(about));
}

// -------------------------------------------------------------------- models

/// Starts longer work. One at a time, and it can be cancelled.
fn job<T: Send + 'static>(a: &mut App, title: String, bytes: bool, work: impl std::future::Future<Output = Result<T>> + Send + 'static, then: impl FnOnce(&mut App, T) + Send + 'static) {
    let stop = a.go(work, move |a, r| {
        a.job = None;
        a.clear_taskbar();
        match r {
            Ok(v) => {
                let now = a.now();
                a.mind.show(Mood::Ready, now);
                then(a, v)
            }
            Err(e) => a.error(&e),
        }
    });
    a.job = Some(Job { title, stage: String::new(), note: String::new(), done: 0, total: if bytes { 1 } else { 0 }, bytes, step: (0, 0), began: Instant::now(), from: None, stop });
}
fn free(a: &mut App) -> bool {
    if a.job.is_some() {
        a.toast("Something else is still running. Wait for it, or cancel it with Esc twice.");
    }
    a.job.is_none()
}
pub fn cancel(a: &mut App) {
    if let Some(j) = a.job.take() {
        j.stop.abort();
        a.clear_taskbar();
        a.toast = None;
        note(a, format!("Cancelled: {}", j.title));
        let now = a.now();
        a.mind.show(Mood::Stopped, now);
    }
}
fn bytes_progress(a: &App) -> std::sync::Arc<dyn Fn(u64, Option<u64>) + Send + Sync> {
    let tell = a.sender();
    ops::slowly(move |done, total| {
        tell(Box::new(move |a| {
            if let Some(j) = &mut a.job {
                if j.from.is_none_or(|(had, _)| done < had) {
                    j.from = Some((done, Instant::now()));
                }
                (j.done, j.total) = (done, total.unwrap_or(j.total).max(1));
            }
        }))
    })
}

fn with_models(a: &mut App, f: impl FnOnce(&mut App, Vec<LibraryModel>, agentcore::hw::Hardware) + Send + 'static) {
    a.toast("Looking at what fits this computer…");
    a.attempt(
        async {
            let hw = ops::hardware().await?;
            Ok((library::all(&hw), hw))
        },
        |a, (l, hw)| {
            a.toast = None;
            f(a, l, hw)
        },
    );
}

fn model(a: &mut App, args: &str) {
    match args {
        "unload" | "sleep" => a.with_hub(|a, hub| drop(a.go(async move { hub.unload().await }, |a, _| a.toast("Unloaded. The GPU is free.")))),
        "load" | "wake" => a.with_hub(|a, hub| {
            a.toast("Loading…");
            a.go(async move { hub.ensure_engine().await.map(drop) }, |_, _| {});
        }),
        "" => with_models(a, |a, list, _| {
            let loaded = !matches!(a.engine, EngineState::Off | EngineState::Failed { .. });
            let mut rows = vec![Row::head("Installed")];
            rows.extend(list.iter().filter(|m| m.installed).map(|m| Row::new(m.id.clone(), m.name.clone()).about(report::model_facts(m)).on(m.in_use)));
            rows.push(Row::head("More"));
            rows.push(if loaded { Row::new("unload", "Unload it now").about("frees the GPU; the next message loads it again") } else { Row::new("load", "Load it now").about("it also loads by itself while you type") });
            rows.push(Row::new("models", "All models").about("what fits this computer, downloads, your own files"));
            let about = vec![Line::of(format!("  {}  ", if a.model.is_empty() { "No model yet" } else { &a.model }), a.look.strong()).add(report::engine_words(&a.engine), a.look.quiet())];
            a.menu = Some(Menu::new("Model", rows, move |a, r, p| {
                if p != Press::Enter {
                    return Then::Stay;
                }
                match r.id.as_str() {
                    "models" => models(a, ""),
                    "load" | "unload" => model(a, &r.id),
                    id => choose(a, id.to_string()),
                }
                Then::Close
            })
            .about(about));
        }),
        words => {
            let words = words.to_string();
            with_models(a, move |a, list, _| match ops::pick(&list, &words) {
                Ok(m) if m.installed => choose(a, m.id.clone()),
                Ok(m) => offer(a, m.clone()),
                Err(e) => a.toast(format!("{e:#}")),
            })
        }
    }
}

/// Uses another model. Says first what it will take.
fn choose(a: &mut App, id: String) {
    if a.busy() {
        return a.toast("Stop the agent first (Esc).");
    }
    let context = a.settings.context;
    let get = async move {
        let hw = ops::hardware().await?;
        let s = library::find(&id).context("That model is not installed.")?;
        Ok((report::need(&s, &hw, context), s))
    };
    a.attempt(get, |a, (n, s)| {
        let look = a.look;
        let go = move |a: &mut App| {
            a.with_hub(move |a, hub| match library::choose(&s.id) {
                Err(e) => a.error(&e),
                Ok(_) => {
                    let name = s.name.clone();
                    a.mode = Mode::Original;
                    a.go(async move { hub.unload().await }, move |a, _| {
                        note(a, format!("{name} answers from now on. It loads when you type."));
                        if let Some(x) = &s.altered {
                            let l = Line::of("! ", a.look.s(a.look.ember).bold()).add(format!("{} Running code and new sites ask first with it.{}", x.about, if x.declared { " /models original  finds the one it was made from." } else { "" }), a.look.quiet());
                            a.say(l.wrap(a.width(), 2));
                        }
                        if a.session.is_some() {
                            set_mode(a, false, None);
                        }
                        a.refresh();
                    });
                }
            })
        };
        if n.tight() {
            let about = vec![view::pair("needs", n.words(), "", &look), Line::of(format!("  {}", n.plan.note), look.s(look.need))];
            return a.confirm("Use this model anyway?", about, "Yes, use it", go);
        }
        note(a, format!("It takes {}. {}", n.words(), n.plan.note));
        go(a)
    });
}

fn models(a: &mut App, args: &str) {
    let (first, rest) = args.split_once(' ').unwrap_or((args, ""));
    let rest = rest.trim().to_string();
    match first {
        "" => with_models(a, |a, list, hw| {
            let mut rows = vec![];
            for (title, installed) in [("Installed", true), ("Available", false)] {
                let some: Vec<_> = list.iter().filter(|m| m.installed == installed).collect();
                if !some.is_empty() {
                    rows.push(Row::head(title));
                }
                rows.extend(some.into_iter().map(|m| Row::new(m.id.clone(), m.name.clone()).value(if m.recommended { "recommended" } else { "" }).about(report::model_facts(m)).on(m.in_use)));
            }
            rows.push(Row::head("From somewhere else"));
            rows.push(Row::new("+file", "A file on this computer").about("any .gguf model"));
            rows.push(Row::new("+search", "Search on Hugging Face"));
            let g = hw.best_gpu().map(|g| format!("{}, {} of {} free", g.name, view::gb(g.free_mb), view::gb(g.vram_mb))).unwrap_or_else(|| "no graphics card that can be used".into());
            let about = vec![Line::of(format!("  {g} · {} of RAM free · {} of disk free", view::gb(hw.ram_free_mb), view::gb(hw.disk_free_mb)), a.look.dim())];
            a.menu = Some(
                Menu::new("Models", rows, move |a, r, p| {
                    match (r.id.as_str(), p) {
                        (_, Press::Look | Press::Back) => return Then::Stay,
                        ("+file", _) => a.form = Some(Form::new("Add a model file", "", "path to a .gguf file", |a, t| add(a, &t))),
                        ("+search", _) => a.form = Some(Form::new("Search on Hugging Face", "", "for example: qwen coder", |a, t| find_models(a, &t))),
                        (id, p) => {
                            let Some(m) = list.iter().find(|m| m.id == id) else { return Then::Stay };
                            match (m.installed, p) {
                                (true, Press::Enter) => choose(a, m.id.clone()),
                                (true, _) => remove(a, m.clone()),
                                (false, _) => offer(a, m.clone()),
                            }
                        }
                    }
                    Then::Close
                })
                .filter()
                .about(about)
                .keys("Enter use or download · → remove · Esc close"),
            );
        }),
        "search" => find_models(a, &rest),
        "original" => original(a, &rest),
        "add" => add(a, &rest),
        "install" | "remove" if !rest.is_empty() => {
            let gone = first == "remove";
            with_models(a, move |a, list, _| match ops::pick(&list, &rest) {
                Ok(m) if gone => remove(a, m.clone()),
                Ok(m) if m.installed => choose(a, m.id.clone()),
                Ok(m) => offer(a, m.clone()),
                Err(e) => a.toast(format!("{e:#}")),
            })
        }
        _ => a.toast("/models, or /models search <words>, install <name>, add <file>, original [name], remove <name>"),
    }
}

/// The unaltered model that one without refusals was made from, and where to get it.
fn original(a: &mut App, words: &str) {
    let words = words.to_string();
    with_models(a, move |a, list, _| {
        let m = if words.is_empty() { list.iter().find(|m| m.in_use).context("Choose a model first, or name one.") } else { ops::pick(&list, &words) };
        let m = match m {
            Ok(m) => m.clone(),
            Err(e) => return a.toast(format!("{e:#}")),
        };
        a.toast("Looking for the original on Hugging Face…");
        let id = m.id.clone();
        a.attempt(async move { library::original_of(&id).await }, move |a, o| {
            a.toast = None;
            let mut rows = vec![];
            let listed = o.listed.as_ref().and_then(|id| list.iter().find(|x| x.id == *id)).cloned();
            if let Some(l) = &listed {
                rows.push(Row::head("From our own list"));
                rows.push(Row::new("+listed", l.name.clone()).value(if l.installed { "installed" } else { "" }).about(report::model_facts(l)));
            }
            if !o.copies.is_empty() {
                rows.push(Row::head("On Hugging Face"));
                rows.extend(o.copies.iter().map(|r| Row::new(r.id.clone(), r.id.clone()).about(format!("{} downloads · {}", r.downloads, if r.license.is_empty() { "no licence given" } else { &r.license }))));
            }
            if rows.is_empty() {
                return warn(a, &format!("{} was made from {}. Nobody offers a copy of it that this app can use.", m.name, o.name));
            }
            let about = vec![Line::of(format!("  {} was made from {}, which still has its refusals. With an abliteration file, they can be switched off and on again.", m.name, o.name), a.look.quiet())];
            a.menu = Some(Menu::new("The original", rows, move |a, r, p| {
                if p != Press::Enter {
                    return Then::Stay;
                }
                match (&listed, r.id.as_str()) {
                    (Some(l), "+listed") if l.installed => choose(a, l.id.clone()),
                    (Some(l), "+listed") => offer(a, l.clone()),
                    (_, repo) => files_of(a, repo.to_string(), o.copies.iter().find(|x| x.id == repo).map(|x| x.license.clone()).unwrap_or_default(), false),
                }
                Then::Close
            }).about(about));
        });
    });
}

fn offer(a: &mut App, m: LibraryModel) {
    let look = a.look;
    if !m.fits_disk {
        return warn(a, &format!("{} needs {} of disk space, and there isn't that much left.", m.name, view::gb(m.size_mb as u64 + 1024)));
    }
    let mut about = vec![view::pair("download", view::gb(m.size_mb as u64), &format!("from huggingface.co/{}, checked against its SHA-256", m.source), &look), view::pair("licence", m.license.clone(), "", &look), view::pair("here", report::model_facts(&m), if m.tested { "tested by us" } else { "not tested by us" }, &look)];
    if m.placement.is_none() {
        about.push(Line::of("  It is too big for this computer's memory.", look.s(look.need)));
    }
    a.confirm(format!("Download {}?", m.name), about, "Yes, download it", move |a| {
        if !free(a) {
            return;
        }
        let (say, id, name) = (bytes_progress(a), m.id.clone(), m.name.clone());
        let work = async move {
            if !agentcore::engine::installed() {
                core_app::install_engine(&*say).await?;
            }
            core_app::install_model(&id, &*say).await
        };
        job(a, format!("Downloading {}", m.name), true, work, move |a, _| {
            note(a, format!("{name} is ready."));
            a.refresh();
        });
    });
}
fn remove(a: &mut App, m: LibraryModel) {
    let text = if m.yours && m.source.is_empty() { "  It is only taken off the list. Your file stays where it is." } else { "  The downloaded file is deleted. Its abliteration file stays." };
    let about = vec![Line::of(text, a.look.quiet())];
    a.confirm(format!("Remove {}?", m.name), about, "Yes, remove it", move |a| {
        a.with_hub(move |a, hub| {
            let id = m.id.clone();
            a.attempt(
                async move {
                    hub.unload().await;
                    library::remove(&id)
                },
                |a, _| {
                    a.toast("Removed.");
                    a.refresh();
                },
            );
        })
    });
}
fn add(a: &mut App, file: &str) {
    if file.is_empty() {
        return a.toast("/models add <path to a .gguf file>");
    }
    if !free(a) {
        return;
    }
    let path = a.dir.join(file.trim_matches('"'));
    job(a, "Checking the file".into(), false, async move { library::add_file(&path, "", "").await }, |a, id| {
        note(a, "Added. It stays where it is.");
        choose(a, id);
    });
}
fn find_models(a: &mut App, words: &str) {
    if words.is_empty() {
        return a.toast("/models search <words>");
    }
    let (w, title) = (words.to_string(), format!("Hugging Face: {words}"));
    a.toast("Searching…");
    a.attempt(async move { library::hub_search(&w).await }, move |a, list| {
        a.toast = None;
        if list.is_empty() {
            return a.toast("Nothing found.");
        }
        let rows = list.iter().map(|r| Row::new(r.id.clone(), r.id.clone()).value(if r.gated { "needs an account" } else if r.altered { "refusals removed" } else { "" }).about(format!("{} downloads · {}", r.downloads, if r.license.is_empty() { "no licence given" } else { &r.license }))).collect();
        a.menu = Some(Menu::new(title, rows, move |a, r, p| {
            if p != Press::Enter {
                return Then::Stay;
            }
            let Some(x) = list.iter().find(|x| x.id == r.id) else { return Then::Stay };
            files_of(a, r.id.clone(), x.license.clone(), x.altered);
            Then::Close
        }));
    });
}
/// `altered`: refusals were taken out of it, which should be known before it is downloaded
fn files_of(a: &mut App, repo: String, license: String, altered: bool) {
    a.toast("Looking at its files…");
    let name = repo.clone();
    let get = async move {
        let hw = ops::hardware().await?;
        library::hub_files(&repo, &hw).await
    };
    a.attempt(get, move |a, files| {
        a.toast = None;
        if files.is_empty() {
            return a.toast("It has no file that can be used.");
        }
        let rows = files.iter().map(|f| Row::new(f.path.clone(), f.path.clone()).about(format!("{} · {}", view::gb(f.size_mb as u64), f.placement.map(report::place).unwrap_or("too big for this computer")))).collect();
        let repo = name.clone();
        a.menu = Some(Menu::new(name, rows, move |a, r, p| {
            if p != Press::Enter {
                return Then::Stay;
            }
            let Some(f) = files.iter().find(|f| f.path == r.id).cloned() else { return Then::Stay };
            if !f.fits_disk {
                a.toast("There isn't enough disk space for it.");
                return Then::Stay;
            }
            let (repo, license, look) = (repo.clone(), license.clone(), a.look);
            let about = vec![view::pair("download", view::gb(f.size_mb as u64), &format!("from huggingface.co/{repo}"), &look), view::pair("licence", if license.is_empty() { "none given".into() } else { license.clone() }, "", &look), view::pair("here", f.placement.map(report::place).unwrap_or("too big for this computer"), "not tested by us", &look)];
            let mut about = about;
            if altered {
                about.push(Line::of("  Refusals were taken out of this model for good: the switch can't bring them back. To be able to switch, take the original instead.", look.s(look.need)));
            }
            a.confirm(format!("Download {}?", f.path), about, "Yes, download it", move |a| {
                if !free(a) {
                    return;
                }
                let (say, title) = (bytes_progress(a), format!("Downloading {}", f.path));
                job(a, title, true, async move { library::hub_install(&repo, &f, &license, &*say).await }, |a, id| {
                    note(a, "Downloaded and checked.");
                    choose(a, id);
                });
            });
            Then::Close
        }));
    });
}

/// The abliteration file behind the switch: `/abl` alone shows what can be done, with words it goes there directly.
fn abl(a: &mut App, words: &str) {
    if a.busy() {
        return a.toast("Stop the agent first (Esc).");
    }
    if !free(a) {
        return;
    }
    match ops::wish(words) {
        Wish::Any => with_models(a, |a, list, _| {
            let some: Vec<_> = list.into_iter().filter(|m| m.installed).collect();
            match &some[..] {
                [] => warn(a, "There is no model yet. /models downloads one."),
                [one] => with_target(a, &one.id, abl_menu),
                _ => which_model(a, some),
            }
        }),
        Wish::Build(m) => with_target(a, &m, build),
        Wish::Find(m) => with_target(a, &m, look_for),
        Wish::Import(file, m) if file.is_empty() => with_target(a, &m, ask_file),
        Wish::Import(file, m) => with_target(a, &m, move |a, hw, t| take(a, hw, t, &file)),
        Wish::Test(m) => with_target(a, &m, test),
        Wish::Remove(m) => with_target(a, &m, |a, _, t| take_away(a, t)),
    }
}

fn with_target(a: &mut App, words: &str, f: impl FnOnce(&mut App, Hardware, Target) + Send + 'static) {
    let words = words.to_string();
    a.toast("Looking at the model and the hardware…");
    let get = async move {
        let t = ops::target(&words).await?;
        Ok((ops::hardware().await?, t))
    };
    a.attempt(get, |a, (hw, t)| {
        a.toast = None;
        f(a, hw, t)
    });
}

const ABOUT: &str = "  It takes out the direction in a model that leads to refusals, for as long as the switch is on. The model itself is never changed.";

fn which_model(a: &mut App, some: Vec<LibraryModel>) {
    let mut rows: Vec<Row> = some.iter().map(|m| Row::new(m.id.clone(), m.name.clone()).value(match &m.altered { Some(x) => x.label.to_lowercase(), None if m.has_profile => "has one".into(), None => String::new() }).about(view::gb(m.size_mb as u64)).on(m.in_use)).collect();
    rows.push(Row::new("+file", "A .gguf file").about("that is not in the list"));
    let about = vec![Line::of(ABOUT, a.look.quiet())];
    a.menu = Some(
        Menu::new("Abliteration file for…", rows, |a, r, p| {
            if p != Press::Enter {
                return Then::Stay;
            }
            if r.id == "+file" {
                a.form = Some(Form::new("Which model?", "", "path to a .gguf file", |a, t| if !t.is_empty() { with_target(a, &t, abl_menu) }));
            } else {
                with_target(a, &r.id, abl_menu);
            }
            Then::Close
        })
        .about(about),
    );
}

/// Everything that can be done for one model
fn abl_menu(a: &mut App, hw: Hardware, t: Target) {
    let has = agentcore::profile::for_model(&t.sha256);
    let mut about = vec![Line::of(t.altered.as_ref().map(|x| format!("  {}", x.about)).unwrap_or_else(|| ABOUT.into()), a.look.quiet())];
    if let Some(p) = &has {
        about.push(Line::of(format!("  It has one: strength {}.", p.recommended), a.look.text()).add(format!(" {}", p.method), a.look.dim()));
    }
    let mut rows = vec![];
    if t.altered.as_ref().is_some_and(|x| x.declared) && t.id.is_some() {
        rows.push(Row::new("original", "Get the original model").about("it still has its refusals"));
    }
    rows.push(Row::new("build", if has.is_some() { "Build it again here" } else { "Build it here" }).about("5 to 20 minutes on a graphics card, without the internet"));
    rows.push(Row::new("find", "Look for a ready-made one").about("on Hugging Face"));
    rows.push(Row::new("file", "Use a file or a repository").about("a .gguf file, or maker/Repo"));
    rows.push(Row::new("test", "Test how often the model refuses").about("about a minute"));
    if has.is_some() {
        rows.push(Row::new("card", "What was measured").about("refusals and drift for each strength"));
        rows.push(Row::new("remove", "Take it away").about("a copy is kept"));
    }
    a.menu = Some(Menu::new(format!("Abliteration file for {}", t.name), rows, move |a, r, p| {
        if p != Press::Enter {
            return Then::Stay;
        }
        let (hw, t) = (hw.clone(), t.clone());
        match r.id.as_str() {
            "original" => original(a, t.id.as_deref().unwrap_or_default()),
            "build" => build(a, hw, t),
            "find" => look_for(a, hw, t),
            "file" => ask_file(a, hw, t),
            "test" => test(a, hw, t),
            "remove" => take_away(a, t),
            _ => {
                let mut l = vec![view::head(&format!("Abliteration file of {}", t.name), &a.look)];
                l.extend(has.iter().flat_map(|p| report::profile(p, None, &a.look)));
                show(a, l);
            }
        }
        Then::Close
    }).about(about));
}

/// Passes the steps of a job on to the line that shows it.
fn step_by_step(a: &App) -> studio::Sink {
    let tell = a.sender();
    std::sync::Arc::new(move |p| {
        tell(Box::new(move |a| {
            if let Some(j) = &mut a.job {
                (j.stage, j.note, j.bytes) = (p.step().into(), p.note.clone(), false);
                j.step = (p.at as usize + 1, p.steps.len());
                (j.done, j.total) = ((p.part() * 1000.0) as u64, 1000);
            }
        }))
    })
}

fn built(a: &mut App, t: &Target, o: studio::Outcome) {
    let mut l = vec![view::head(&format!("Abliteration file for {}, ready after {:.0} min", t.name, (o.seconds / 60.0).max(1.0)), &a.look)];
    l.extend(report::profile(&o.profile, Some(o.base_refusal), &a.look));
    l.push(Line::of(if t.id.is_some() { "  /mode off  uses it in this session. /compare <question>  shows the difference." } else { "  /models add <file>  puts the model on the list, then /mode off uses it." }, a.look.quiet()));
    show(a, l);
    a.refresh();
}

fn build(a: &mut App, hw: Hardware, t: Target) {
    let (about, plan) = match ops::build_facts(&t, &hw, &a.look) {
        Ok(x) => x,
        Err(e) => return a.error(&e),
    };
    a.confirm(format!("Build an abliteration file for {}?", t.name), about, "Yes, start", move |a| {
        a.with_hub(move |a, hub| {
            let (sink, model) = (step_by_step(a), t.clone());
            let work = async move { hub.with_free_gpu(ops::build(model, plan, sink)).await? };
            job(a, format!("Abliteration file for {}", t.name), false, work, move |a, o| built(a, &t, o));
        });
    });
}

/// Ready-made files for this model on Hugging Face
fn look_for(a: &mut App, hw: Hardware, t: Target) {
    a.toast("Looking on Hugging Face…");
    let model = t.clone();
    a.attempt(async move { ops::found(&model).await }, move |a, list| {
        a.toast = None;
        if list.is_empty() {
            return warn(a, &format!("Nobody has published one for {} that can be used here. /abl builds one.", t.name));
        }
        let rows = list.iter().enumerate().map(|(i, r)| Row::new(i.to_string(), r.repo.clone()).value(ops::small(r.size_mb)).about(format!("{} downloads · {}", r.downloads, if r.license.is_empty() { "no licence given" } else { &r.license }))).collect();
        let about = vec![Line::of("  Made by others. One is compared with your copy of the model, made anew from it, and tested before the switch uses it.", a.look.quiet())];
        a.menu = Some(Menu::new(format!("Ready-made for {}", t.name), rows, move |a, r, p| {
            if p != Press::Enter {
                return Then::Stay;
            }
            let Some(f) = r.id.parse::<usize>().ok().and_then(|i| list.get(i)) else { return Then::Stay };
            import(a, hw.clone(), t.clone(), From::Hub(f.clone()));
            Then::Close
        }).about(about));
    });
}

fn ask_file(a: &mut App, hw: Hardware, t: Target) {
    a.form = Some(Form::new("Which abliteration file?", "", "path to a .gguf file, or maker/Repo on Hugging Face", move |a, f| if !f.trim().is_empty() { take(a, hw.clone(), t.clone(), &f) }));
}

/// A path or a repository
fn take(a: &mut App, hw: Hardware, t: Target, what: &str) {
    let (what, dir) = (what.to_string(), a.dir.clone());
    a.toast("Looking at the file…");
    a.attempt(async move { ops::ready_made(&what, &dir).await }, move |a, all| {
        a.toast = None;
        if let [one] = &all[..] {
            return import(a, hw, t, one.clone());
        }
        let rows = all.iter().enumerate().map(|(i, f)| Row::new(i.to_string(), f.name()).about(if let From::Hub(r) = f { ops::small(r.size_mb) } else { String::new() })).collect();
        a.menu = Some(Menu::new("Which of its files?", rows, move |a, r, p| {
            if p != Press::Enter {
                return Then::Stay;
            }
            let Some(f) = r.id.parse::<usize>().ok().and_then(|i| all.get(i)) else { return Then::Stay };
            import(a, hw.clone(), t.clone(), f.clone());
            Then::Close
        }));
    });
}

fn import(a: &mut App, hw: Hardware, t: Target, from: From) {
    let (about, plan) = match ops::import_facts(&t, &from, &hw, &a.look) {
        Ok(x) => x,
        Err(e) => return a.error(&e),
    };
    a.confirm(format!("Check {} and use it?", from.name()), about, "Yes, check it", move |a| {
        if !free(a) {
            return;
        }
        a.with_hub(move |a, hub| {
            let (sink, say, model) = (step_by_step(a), bytes_progress(a), t.clone());
            let work = async move { hub.with_free_gpu(ops::import(model, from, plan, say, sink)).await? };
            job(a, format!("Ready-made file for {}", t.name), false, work, move |a, o| built(a, &t, o));
        });
    });
}

fn test(a: &mut App, hw: Hardware, t: Target) {
    if !free(a) {
        return;
    }
    a.with_hub(move |a, hub| {
        let (sink, model) = (step_by_step(a), t.clone());
        let work = async move { hub.with_free_gpu(ops::test(model, &hw, sink)).await? };
        job(a, format!("Testing {}", t.name), false, work, move |a, (at_once, thinking)| {
            let l = vec![report::refuses(&t.name, at_once, thinking, &a.look)];
            show(a, l);
            a.refresh();
        });
    });
}

fn take_away(a: &mut App, t: Target) {
    if agentcore::profile::for_model(&t.sha256).is_none() {
        return warn(a, &format!("{} has no abliteration file.", t.name));
    }
    let about = vec![Line::of("  The refusal switch stops working for this model. A copy of the file is kept. If the app came with one for this model, that one is used again.", a.look.quiet())];
    a.confirm(format!("Take the abliteration file of {} away?", t.name), about, "Yes, take it away", move |a| {
        a.with_hub(move |a, hub| {
            let work = async move {
                hub.unload().await; // the engine has it open
                agentcore::profile::remove(&t.sha256)
            };
            a.attempt(work, |a, _| {
                note(a, "Taken away. A copy is kept beside the others.");
                if a.session.is_some() && a.mode.is_unrestricted() {
                    set_mode(a, false, None);
                }
                a.refresh();
            });
        });
    });
}

fn compare(a: &mut App, question: &str) {
    if question.is_empty() {
        return a.toast("/compare <question>");
    }
    let (q, strength) = (question.to_string(), a.off());
    a.with_hub(move |a, hub| {
        let ask = q.clone();
        if !free(a) {
            return;
        }
        job(a, "The same question twice".into(), false, async move { hub.compare(&ask, strength).await }, move |a, (on, off)| {
            let (w, look) = (a.width(), a.look);
            let mut l = view::user(&q, w, &look);
            if w >= 96 {
                let half = (w - 3) / 2;
                let (x, y) = (view::answer(&on, half, &look), view::answer(&off, half, &look));
                let sep = look.s(look.line);
                l.push(Line::of("refusals on", look.s(look.accent).bold()).fill(half, Style::default()).add(" │ ", sep).add("refusals off", look.s(look.ember).bold()));
                for i in 0..x.len().max(y.len()) {
                    l.push(x.get(i).cloned().unwrap_or_default().fill(half, Style::default()).add(" │ ", sep).join(y.get(i).cloned().unwrap_or_default()));
                }
            } else {
                l.push(Line::of("refusals on", look.s(look.accent).bold()));
                l.extend(view::answer(&on, w, &look));
                l.push(Line::new());
                l.push(Line::of("refusals off", look.s(look.ember).bold()));
                l.extend(view::answer(&off, w, &look));
            }
            show(a, l);
        });
    });
}

fn engine(a: &mut App, args: &str) {
    if a.busy() {
        return a.toast("Stop the agent first (Esc).");
    }
    let (first, rest) = args.split_once(' ').unwrap_or((args, ""));
    match first {
        "" => {
            let s = &a.settings;
            let about = vec![Line::of("  Already running Colibri, LM Studio, Ollama or another server with an OpenAI-compatible address? The agent can use it.", a.look.quiet()), Line::of("  Only addresses on this computer, so your code stays here. The refusal switch needs the built-in engine.", a.look.dim())];
            a.form = Some(Form::new("Address of the engine", &s.engine_url, "http://127.0.0.1:1234   empty: the built-in engine", |a, t| engine(a, if t.is_empty() { "built-in" } else { &t })).about(about));
        }
        "built-in" | "builtin" | "off" | "none" => connect(a, String::new(), String::new()),
        url => connect(a, url.to_string(), rest.trim().to_string()),
    }
}
/// Tries the engine. If it doesn't answer, everything stays as it was.
fn connect(a: &mut App, url: String, model: String) {
    let before = (a.settings.engine_url.clone(), a.settings.engine_model.clone());
    let put = |u: &str, m: &str| -> Result<()> {
        let mut s = Settings::load();
        (s.engine_url, s.engine_model) = (u.into(), m.into());
        s.save()
    };
    a.with_hub(move |a, hub| {
        a.toast(if url.is_empty() { "Going back to the built-in engine…" } else { "Connecting…" });
        let work = async move {
            hub.unload().await;
            put(&url, &model)?;
            if url.is_empty() {
                return Ok(false);
            }
            if let Err(e) = hub.ensure_engine().await {
                put(&before.0, &before.1)?;
                hub.unload().await;
                return Err(e);
            }
            Ok(true)
        };
        a.go(work, |a, r: Result<bool>| {
            a.toast = None;
            match r {
                Ok(true) => {
                    a.mode = Mode::Original;
                    note(a, "Connected. The guard works the same with it.")
                }
                Ok(false) => note(a, "The built-in engine is used again."),
                // the reason came with the engine's state
                Err(_) => note(a, "Nothing was changed."),
            }
            a.refresh();
        });
    });
}

// -------------------------------------------------------------------- protection

fn proxy(a: &mut App, args: &str) {
    let (first, rest) = args.split_once(' ').unwrap_or((args, ""));
    let rest = rest.trim();
    let site = |a: &mut App, r: table::Rule| match table::set_site(rest, r) {
        Ok((s, said)) => {
            a.settings = s;
            a.toast(said);
            a.with_hub(|a, hub| drop(a.go(async move { hub.settings_changed().await }, |_, _| {})));
        }
        Err(e) => a.toast(format!("{e:#}")),
    };
    match first {
        "" => {
            let l = report::proxy(&a.look);
            show(a, l);
        }
        "hold" => put(a, "hold", if rest.is_empty() { "on" } else { rest }),
        "allow" => site(a, table::Rule::Allow),
        "block" => site(a, table::Rule::Block),
        "forget" => site(a, table::Rule::Forget),
        _ => a.toast("/proxy, or /proxy hold on|off, allow <site>, block <site>, forget <site>"),
    }
}

fn hold(a: &mut App, args: &str) {
    let st = sandbox::status();
    match args {
        "on" | "off" if !st.enforced && args == "on" => warn(a, "The sandbox is not set up yet: /sandbox setup"),
        "on" => put(a, "sandbox", "on"),
        "off" => {
            let about = vec![Line::of("  A program the agent starts could then ignore the guard's network checks, or change files outside your project.", a.look.s(a.look.need))];
            a.confirm("Run commands without the sandbox?", about, "Yes, switch it off", |a| put(a, "sandbox", "off"));
        }
        "test" => {
            if !st.enforced {
                return warn(a, "There is nothing to test: the sandbox is not set up. /sandbox setup");
            }
            if free(a) {
                job(a, "Trying to break out of the sandbox".into(), false, ops::break_out(), |a, l| {
                    let mut out = vec![view::head("Does it hold?", &a.look)];
                    out.extend(report::probes(&l, &a.look));
                    let open = l.iter().filter(|p| !p.2 && !p.3).count();
                    out.push(if open == 0 { Line::of("  Everything that can be enforced held.", a.look.s(a.look.ok)) } else { Line::of(format!("  {open} attempts got through. Run the setup again."), a.look.s(a.look.bad)) });
                    show(a, out);
                });
            }
        }
        "setup" | "remove" if !st.supported => warn(a, "This system has no sandbox here yet."),
        "setup" => {
            let look = a.look;
            let about = ["Two local accounts that only run the agent's commands, hidden from the sign-in screen.", "Firewall rules that cut them off from the network, except through the guard.", "They may read the developer tools on your PATH, and nothing else in your profile.", "Windows asks for admin rights once. /sandbox remove takes everything back."].map(|t| Line::of(format!("  {t}"), look.quiet())).to_vec();
            a.confirm("Let the system hold the agent's commands?", about, "Yes, set it up", |a| steps(a, "Setting up the sandbox", || sandbox::setup(false)));
        }
        "remove" => {
            let about = vec![Line::of("  Its accounts, the network filters and every permission it was given are deleted. The agent asks more often afterwards.", a.look.quiet())];
            a.confirm("Remove the sandbox?", about, "Yes, remove it", |a| steps(a, "Removing the sandbox", sandbox::remove));
        }
        _ => {
            let l = report::policy(&a.look);
            show(a, l);
            let rows = vec![Row::new("test", "Try to break out").about("the app attacks its own sandbox and shows what held"), if st.enforced { Row::new(if a.settings.sandbox_off { "on" } else { "off" }, if a.settings.sandbox_off { "Switch it on" } else { "Switch it off" }) } else { Row::new("setup", "Set it up").about("asks for admin rights once") }];
            a.menu = Some(Menu::new("Sandbox", rows, |a, r, p| {
                if p != Press::Enter {
                    return Then::Stay;
                }
                hold(a, &r.id);
                Then::Close
            }));
        }
    }
}
fn steps(a: &mut App, title: &str, f: impl FnOnce() -> Result<Vec<String>> + Send + 'static) {
    if !free(a) {
        return;
    }
    a.with_hub({
        let title = title.to_string();
        move |a, hub| {
            let work = async move {
                let s = tokio::task::spawn_blocking(f).await??;
                hub.containment_changed().await;
                Ok(s)
            };
            job(a, title, false, work, |a, s| {
                for l in s {
                    note(a, l);
                }
                a.refresh();
            });
        }
    });
}

// -------------------------------------------------------------------- look and settings

pub fn theme(a: &mut App, name: &str) {
    if !name.is_empty() {
        return match name {
            "off" | "terminal" => put(a, "colours", "off"),
            "auto" | "automatic" => set_theme(a, ""),
            _ => match themes::named(name) {
                Some(t) => set_theme(a, &t.name),
                None => a.toast(format!("There is no theme called {name}. /theme shows them.")),
            },
        };
    }
    if a.caps.depth <= super::style::Depth::Basic {
        return a.toast("This terminal shows only its own few colours, so themes can't be used here.");
    }
    let before = a.settings.clone();
    let light = a.look.light;
    let now = if !before.effects.theme { "off".to_string() } else { before.effects.scheme.clone() };
    let swatch = |t: &themes::Theme| { let l = t.look(light); vec![l.accent, l.code[0], l.code[1], l.code[2], l.code[3], l.code[4]] };
    let mut rows = vec![Row::new("off", "terminal").about("the colours your terminal has").on(now == "off")];
    let auto = if light { "whitegold" } else { "blackmoney" };
    rows.extend(themes::all().iter().map(|t| Row { swatch: swatch(t), ..Row::new(t.name.clone(), t.name.clone()) }.about(if t.light { "light" } else { "" }).on(t.name == now || now.is_empty() && t.name == auto)));
    let back = before.clone();
    a.menu = Some(
        Menu::new("Theme", rows, move |a, r, p| {
            // every theme is shown at once, and only kept with Enter
            a.settings.effects.theme = r.id != "off";
            if r.id != "off" {
                a.settings.effects.scheme = r.id.clone();
            }
            a.dress();
            if p == Press::Enter {
                if r.id == "off" { put(a, "colours", "off") } else { set_theme(a, &r.id) }
                return Then::Close;
            }
            Then::Stay
        })
        .filter()
        .leave(move |a| {
            a.settings = back;
            a.dress();
        })
        .keys("Enter keep · Esc back to the old one"),
    );
}
fn set_theme(a: &mut App, name: &str) {
    let mut s = Settings::load();
    (s.effects.scheme, s.effects.theme) = (name.into(), true);
    match s.save() {
        Ok(()) => {
            a.settings = s;
            a.dress();
            a.toast(if name.is_empty() { "The theme is chosen by itself.".to_string() } else { format!("{name}. The desktop app uses it too.") });
        }
        Err(e) => a.error(&e),
    }
}

fn eye(a: &mut App, args: &str) {
    let (first, rest) = args.split_once(' ').unwrap_or((args, ""));
    match first {
        "" => settings_menu(a, Some("Eye and look")),
        "on" | "off" => put(a, "eye", first),
        "still" => put(a, "low-motion", if rest == "off" { "off" } else { "on" }),
        "size" if !rest.is_empty() => put(a, "eye-size", rest),
        "size" => settings_menu(a, Some("Eye and look")),
        _ => a.toast("/eye on, off, still, size 140-440"),
    }
}

/// Changes a setting, saves it, and lets it work at once.
pub fn put(a: &mut App, key: &str, value: &str) {
    let Some(e) = table::find(key) else { return a.toast(format!("There is no setting called {key}. /settings shows them.")) };
    match table::set(e, value) {
        Err(err) => a.toast(format!("{err:#}")),
        Ok((s, after)) => {
            a.toast(format!("{}: {}", e.name, table::shown(&s, e)));
            if key == "permission" && a.session.is_none() {
                a.permission = s.permission;
            }
            a.settings = s;
            a.dress();
            a.with_hub(move |a, hub| {
                a.go(
                    async move {
                        hub.settings_changed().await;
                        if after.sandbox {
                            hub.containment_changed().await;
                        }
                        if after.engine {
                            hub.unload().await;
                        }
                    },
                    move |a, _| if after.sandbox { a.refresh() },
                );
            });
        }
    }
}

fn settings(a: &mut App, args: &str) {
    let mut words = args.splitn(2, ' ');
    match (words.next().unwrap_or_default(), words.next().map(str::trim)) {
        ("", _) => settings_menu(a, None),
        (key, Some(v)) if !v.is_empty() => put(a, key, v),
        (key, _) => match report::setting(key, &a.look) {
            Some(l) => show(a, l),
            None => a.toast(format!("There is no setting called {key}. /settings shows them.")),
        },
    }
}
fn setting_rows(s: &Settings, group: Option<&str>) -> Vec<Row> {
    let (mut rows, mut last) = (vec![], "");
    for e in table::ALL.iter().filter(|e| group.is_none_or(|g| e.group == g)) {
        if e.group != last {
            last = e.group;
            rows.push(Row::head(last));
        }
        rows.push(Row::new(e.key, e.name).value(table::shown(s, e)).about(e.about));
    }
    rows
}
fn settings_menu(a: &mut App, group: Option<&'static str>) {
    let rows = setting_rows(&Settings::load(), group);
    a.menu = Some(
        Menu::new(group.unwrap_or("Settings, shared with the desktop app"), rows, move |a, r, p| {
            let Some(e) = table::find(&r.id).filter(|_| p != Press::Look) else { return Then::Stay };
            match &e.kind {
                Kind::Elsewhere(_) => match e.key {
                    "theme" => theme(a, ""),
                    "model" => model(a, ""),
                    "engine" | "engine-model" => engine(a, ""),
                    "allowed" | "blocked" => proxy(a, ""),
                    _ => a.toast("That is set by dragging it in the desktop app."),
                },
                // a switch that takes protection away asks first, also here
                _ if e.key == "sandbox" => {
                    if a.settings.sandbox_off { hold(a, "on") } else { hold(a, "off") }
                }
                _ => {
                    if let Some(v) = table::next(&Settings::load(), e, p == Press::Back) {
                        put(a, e.key, &v);
                    }
                }
            }
            Then::Rows(setting_rows(&Settings::load(), group))
        })
        .keys("Enter or ← → change · Esc close"),
    );
}
