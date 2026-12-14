//! How the conversation looks: one function for each kind of entry. Used by the interface and by the plain mode.

use phobic_core::changes::Diff;
use phobic_core::guard::{truncate, ApprovalRequest, GuardEvent};
use phobic_core::policy::Verdict;
use phobic_core::store::{Item, ItemBody, Level, Offer, ToolState};

use crate::tui::md::Markdown;
use crate::tui::style::{Ink, Line, Style};
use crate::tui::themes::Look;

/// Sign, what it does, what it did
pub fn verb(tool: &str) -> (&'static str, &'static str, &'static str) {
    match tool {
        "run_command" => ("$", "running", "ran"),
        "read_file" => ("▸", "reading", "read"),
        "write_file" => ("+", "writing", "wrote"),
        "edit_file" => ("~", "editing", "edited"),
        "list_dir" => ("▸", "listing", "listed"),
        "search" => ("/", "searching", "searched"),
        "fetch_url" => ("↔", "opening", "opened"),
        _ => ("▸", "doing", "did"),
    }
}

/// One line, whatever it was: a command of several lines must not look like one line.
pub fn flat(text: &str, max: usize) -> String {
    truncate(&text.trim().replace("\r\n", " ↵ ").replace('\n', " ↵ "), max)
}

pub fn seconds(ms: u32) -> String {
    match ms {
        0..=999 => format!("{:.1} s", ms as f32 / 1000.0),
        1_000..=59_999 => format!("{:.0} s", ms as f32 / 1000.0),
        _ => format!("{}:{:02} min", ms / 60_000, ms / 1000 % 60),
    }
}
pub fn many(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}
pub fn gb(mb: u64) -> String {
    if mb < 1000 { format!("{mb} MB") } else { format!("{:.1} GB", mb as f64 / 1024.0) }
}
pub fn ago(at: i64) -> String {
    let s = (phobic_core::store::now_ms() - at).max(0) / 1000;
    match s {
        0..=59 => "now".into(),
        60..=3599 => format!("{} min", s / 60),
        3600..=86_399 => format!("{} h", s / 3600),
        _ => format!("{} d", s / 86_400),
    }
}
/// A path as short as it can be told
pub fn path(p: &str) -> String {
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
    match p.strip_prefix(&home).filter(|_| !home.is_empty()) {
        Some(rest) => format!("~{}", rest.replace('\\', "/")),
        None => p.replace('\\', "/"),
    }
}

pub fn user(text: &str, width: usize, look: &Look) -> Vec<Line> {
    let mut out = vec![Line::new()];
    for (i, l) in text.lines().enumerate() {
        let mark = if i == 0 { "› " } else { "  " };
        out.extend(Line::of(mark, look.s(look.accent).bold()).add(l, look.strong()).wrap(width, 2));
    }
    out.push(Line::new());
    out
}

pub fn answer(text: &str, width: usize, look: &Look) -> Vec<Line> {
    let mut m = Markdown::default();
    let mut out: Vec<Line> = text.lines().flat_map(|l| m.line(l, width, look)).collect();
    out.extend(m.finish(width, look));
    out
}

/// The end of a program's output.
pub fn tail(output: &str, most: usize, width: usize, look: &Look) -> Vec<Line> {
    let lines: Vec<&str> = output.lines().map(str::trim_end).filter(|l| !l.is_empty()).collect();
    let mut out = vec![];
    if lines.len() > most {
        out.push(Line::of("  ┊ ", look.s(look.line)).add(format!("{} more lines above (Ctrl+O)", lines.len() - most), look.dim()));
    }
    for l in &lines[lines.len().saturating_sub(most)..] {
        out.push(Line::of("  ┊ ", look.s(look.line)).add(*l, look.quiet()).cut(width));
    }
    out
}

/// A step of the agent, finished or not.
pub fn step(body: &ItemBody, width: usize, look: &Look) -> Vec<Line> {
    match body {
        ItemBody::Tool { name, target, state, note, output, ms, added, removed, contained, .. } => {
            let (sign, doing, did) = verb(name);
            let running = matches!(state, ToolState::Running | ToolState::Waiting);
            let colour = match state {
                ToolState::Blocked => look.bad,
                ToolState::Failed => look.need,
                _ if running => look.accent,
                _ => look.ok,
            };
            let mut right = Line::new();
            if added + removed > 0 {
                right = right.add(format!("+{added} "), look.s(look.ok)).add(format!("−{removed}"), look.s(look.bad));
            }
            if *ms > 900 && name == "run_command" {
                right = right.add(format!("  {}", seconds(*ms)), look.dim());
            }
            if *contained && name == "run_command" {
                right = right.add("  held", look.dim());
            }
            let word = match state {
                ToolState::Blocked => "refused",
                ToolState::Stopped => "stopped",
                ToolState::Waiting => "waits",
                _ if running => doing,
                _ => did,
            };
            let short = if matches!(state, ToolState::Done) && !note.is_empty() && note.len() < 40 && added + removed == 0 { format!("  {note}") } else { String::new() };
            let left = Line::of(format!("{sign} "), look.s(colour).bold()).add(format!("{word} "), look.dim()).add(flat(target, 400), look.text()).add(short, look.dim());
            let mut out = vec![left.apart(right, width, Style::default())];
            if matches!(state, ToolState::Blocked | ToolState::Failed) && !note.is_empty() {
                out.extend(Line::of("  ", Style::default()).add(note.as_str(), look.s(colour)).wrap(width, 2));
            }
            if name == "run_command" && !running {
                out.extend(tail(output, if *state == ToolState::Failed { 10 } else { 4 }, width, look));
            }
            out
        }
        ItemBody::Check { command, state, output, ms } => {
            let (mark, colour, word) = match state {
                ToolState::Done => ("✓", look.ok, "it passes"),
                ToolState::Failed => ("×", look.bad, "it fails"),
                ToolState::Running => ("$", look.accent, "checking"),
                _ => ("·", look.faint, "it could not tell"),
            };
            let mut out = vec![Line::of(format!("{mark} "), look.s(colour).bold()).add(format!("{word} "), look.s(colour)).add(flat(command, 200), look.text()).apart(Line::of(if *ms > 0 { seconds(*ms) } else { String::new() }, look.dim()), width, Style::default())];
            if *state == ToolState::Failed {
                out.extend(tail(output, 10, width, look));
            }
            out
        }
        _ => vec![],
    }
}

pub fn notice(level: Level, text: &str, offer: Option<Offer>, width: usize, look: &Look) -> Vec<Line> {
    let (mark, colour) = match level { Level::Info => ("·", look.soft), Level::Warning => ("!", look.need), Level::Error => ("×", look.bad) };
    let mut out = Line::of(format!("{mark} "), look.s(colour).bold()).add(text, look.s(colour)).wrap(width, 2);
    let how = match offer {
        Some(Offer::RetryUnrestricted) => "/mode off  and send it again: the model answers directly. The protection stays on.",
        Some(Offer::RetryStronger) => "/mode strong  and send it again.",
        Some(Offer::AllowLocal) => "/project local on  lets this project's commands reach programs on this computer.",
        Some(Offer::Continue) => "Type  continue  to let it go on.",
        None => "",
    };
    if !how.is_empty() {
        out.extend(Line::of("  ", Style::default()).add(how, look.dim()).wrap(width, 2));
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn end(ms: u32, steps: u32, read: u32, written: u32, speed: f32, files: u32, stopped: bool, width: usize, look: &Look) -> Vec<Line> {
    let mut parts = vec![if stopped { format!("stopped after {}", seconds(ms)) } else { seconds(ms) }];
    if steps > 1 {
        parts.push(format!("{steps} steps"));
    }
    if written > 0 {
        parts.push(format!("{read} tokens read, {written} written{}", if speed > 0.0 { format!(" at {speed:.0}/s") } else { String::new() }));
    }
    if files > 0 {
        parts.push(format!("{} changed, /undo takes it back", many(files as usize, "file")));
    }
    vec![Line::of("── ", look.s(look.line)).add(parts.join(" · "), look.dim()).cut(width)]
}

/// A change line by line. `most`: how many of them
pub fn diff(d: &Diff, most: usize, width: usize, look: &Look) -> Vec<Line> {
    if d.binary {
        return vec![Line::of("  (not a text file)", look.dim())];
    }
    let total: usize = d.hunks.iter().map(|h| h.lines.len()).sum();
    let (mut out, mut n) = (vec![], 0);
    for (i, h) in d.hunks.iter().enumerate() {
        if n >= most {
            break;
        }
        if i > 0 {
            out.push(Line::of("       …", look.dim()));
        }
        for l in &h.lines {
            if n >= most {
                break;
            }
            n += 1;
            let colour = match l.tag.as_str() { "+" => look.ok, "-" => look.bad, _ => look.faint };
            let no = l.new.or(l.old).map(|n| n.to_string()).unwrap_or_default();
            let mut line = Line::of(format!("{no:>5} "), look.dim()).add(if l.tag == "-" { "− " } else if l.tag == "+" { "+ " } else { "  " }, look.s(colour).bold());
            for (changed, text) in &l.parts {
                let s = look.s(match l.tag.as_str() { "+" | "-" if *changed => look.ink, "+" | "-" => colour, _ => look.soft });
                let back = if l.tag == "+" { look.plus } else { look.minus };
                let marked = if back == Ink::Plain { s.underline() } else { Style { bg: back, ..s } };
                line = line.add(text.trim_end_matches(['\r', '\n']), if *changed { marked } else { s });
            }
            out.push(line.cut(width));
        }
    }
    if total > n || d.cut {
        out.push(Line::of(format!("       … {} more lines", total - n), look.dim()));
    }
    out
}

/// A question of the guard as a title
pub fn question(r: &ApprovalRequest) -> String {
    if r.layer == "network" {
        return format!("Let the command connect to {}?", r.host.as_ref().unwrap_or(&r.target));
    }
    let t = flat(&r.target, 120);
    match r.action.as_str() {
        "run_command" => "Run this command?".into(),
        "write_file" => format!("Write {t}?"),
        "edit_file" => format!("Change {t}?"),
        "read_file" => format!("Read {t}?"),
        "list_dir" => format!("List {t}?"),
        "fetch_url" => "Open this address?".into(),
        other => format!("{other} {t}?"),
    }
}
/// What "for this session" would cover
pub fn scope(r: &ApprovalRequest) -> Option<String> {
    let s = r.scope.as_deref()?;
    Some(if s == "edits" { "all edits in this session".into() } else { format!("{} in this session", s.trim_start_matches("command:").trim_end_matches('+')) })
}

pub fn event(e: &GuardEvent, width: usize, look: &Look) -> Line {
    let (word, colour) = match e.verdict { Verdict::Allow => ("allowed", look.ok), Verdict::Ask => ("asked", look.need), Verdict::Deny => ("refused", look.bad) };
    let who = if e.decided_by == "you" { " by you" } else { "" };
    let size = |n: u64| if n < 10_000 { format!("{n} B") } else { format!("{} KB", n / 1024) };
    let traffic = if e.sent + e.received > 0 { format!("  {} out, {} in", size(e.sent), size(e.received)) } else { String::new() };
    Line::of(format!("{:>6}  ", ago(e.at)), look.dim())
        .add(format!("{:<16}", format!("{word}{who}")), look.s(colour))
        .add(format!("{:<12} ", truncate(&e.action, 12)), look.quiet())
        .add(flat(&e.target, 160), look.text())
        .add(format!("  {}{traffic}", e.reason), look.dim())
        .cut(width)
}

/// An entry of a saved session.
pub fn item(i: &Item, width: usize, look: &Look) -> Vec<Line> {
    match &i.body {
        ItemBody::User { text, .. } => user(text, width, look),
        ItemBody::Assistant { text } => {
            let mut l = answer(text, width, look);
            l.push(Line::new());
            l
        }
        ItemBody::Thinking { ms, .. } => vec![Line::of(format!("· thought for {}", seconds(*ms)), look.dim().italic())],
        b @ (ItemBody::Tool { .. } | ItemBody::Check { .. }) => step(b, width, look),
        ItemBody::Notice { level, text, offer } => notice(*level, text, *offer, width, look),
        ItemBody::End { ms, steps, tokens_read, tokens_written, tokens_per_s, files, stopped } => end(*ms, *steps, *tokens_read, *tokens_written, *tokens_per_s, *files, *stopped, width, look),
    }
}

/// A list with names on the left: the form of most reports.
pub fn pair(name: &str, value: impl Into<String>, about: &str, look: &Look) -> Line {
    let value: String = value.into();
    let gap = if about.is_empty() { String::new() } else { format!("  {about}") };
    Line::of(format!("  {name:<14}"), look.dim()).add(value, look.text()).add(gap, look.dim())
}
pub fn head(title: &str, look: &Look) -> Line {
    Line::of(title, look.s(look.accent).bold())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_cannot_hide_a_second_line() {
        let look = Look::terminal(false);
        let b = ItemBody::Tool { name: "run_command".into(), target: "echo hi\ndel *".into(), state: ToolState::Running, note: String::new(), output: String::new(), ms: 0, changes: vec![], added: 0, removed: 0, contained: false };
        assert!(step(&b, 80, &look)[0].text().contains("echo hi ↵ del *"));
    }

    #[test]
    fn lines_fit() {
        let look = Look::terminal(false);
        for w in [24, 60, 120] {
            let b = ItemBody::Tool { name: "edit_file".into(), target: "a/very/long/path/to/some/file/that/goes/on/main.rs".into(), state: ToolState::Done, note: String::new(), output: String::new(), ms: 4000, changes: vec![], added: 12, removed: 3, contained: true };
            assert!(step(&b, w, &look).iter().all(|l| l.width() <= w));
            assert!(answer("# Title\n\nSome words that go on and on and on until the line is full.\n\n- a\n- b", w, &look).iter().all(|l| l.width() <= w));
        }
        assert_eq!(seconds(61_000), "1:01 min");
    }
}
