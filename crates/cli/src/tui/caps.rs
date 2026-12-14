//! What this terminal can do, and what you want it to do.

use std::io::IsTerminal;

use crossterm::event::Event;

use super::style::Depth;

#[derive(Clone, Copy, Debug)]
pub struct Caps {
    pub depth: Depth,
    pub unicode: bool,
    /// Pictures may move
    pub motion: bool,
    /// Keys can be read one by one and the cursor can be moved: the full interface works
    pub live: bool,
}

/// `--no-color`, `--ascii`, `--no-motion`, `--plain`: stronger than everything that is found out
#[derive(Clone, Copy, Debug, Default)]
pub struct Wish {
    pub no_color: bool,
    pub ascii: bool,
    pub still: bool,
    pub plain: bool,
}

/// Windows' own setting for less motion
fn system_still() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
        let mut on: i32 = 1;
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut _ as *mut _, 0) != 0 && on == 0
    }
    #[cfg(not(windows))]
    false
}

pub fn find(wish: Wish) -> Caps {
    let (out, input) = (std::io::stdout().is_terminal(), std::io::stdin().is_terminal());
    // turns the escape sequences on in older Windows consoles, and says whether it has them
    #[cfg(windows)]
    let ansi = !out || crossterm::ansi_support::supports_ansi();
    #[cfg(not(windows))]
    let ansi = true;
    decide(wish, out, input, ansi, |k| std::env::var(k).ok().filter(|v| !v.is_empty()), system_still())
}

fn decide(wish: Wish, out: bool, input: bool, ansi: bool, var: impl Fn(&str) -> Option<String>, still: bool) -> Caps {
    let term = var("TERM").unwrap_or_default();
    let dumb = term == "dumb" || !ansi;
    let forced = var("FORCE_COLOR").or_else(|| var("CLICOLOR_FORCE")).is_some_and(|v| v != "0");
    let depth = if !forced && (!out || dumb) {
        Depth::Bare
    } else if wish.no_color || var("NO_COLOR").is_some() {
        Depth::None
    } else if cfg!(windows) || var("WT_SESSION").is_some() || var("COLORTERM").is_some_and(|c| c.contains("truecolor") || c.contains("24bit")) || matches!(var("TERM_PROGRAM").as_deref(), Some("iTerm.app" | "WezTerm" | "ghostty" | "vscode")) {
        Depth::True
    } else if term.contains("256") {
        Depth::Many
    } else {
        Depth::Basic
    };
    // a Windows console is written to in Unicode, whatever its code page is; a pipe gets UTF-8
    let utf8 = cfg!(windows) || ["LC_ALL", "LC_CTYPE", "LANG"].iter().find_map(|k| var(k)).is_some_and(|l| { let l = l.to_lowercase(); l.contains("utf-8") || l.contains("utf8") });
    let live = out && input && !dumb && !wish.plain;
    Caps { depth, unicode: utf8 && !wish.ascii && phobic_core::paths::var("ASCII").is_none(), motion: live && !wish.still && !still && var("CI").is_none() && phobic_core::paths::var("NO_MOTION").is_none(), live }
}

/// Asks the terminal whether it can show pictures between lines of text (Sixel), and how many points of one a character
/// is large. Also returns what you typed meanwhile. Needs raw mode, and nobody else may read keys yet.
#[cfg(windows)]
pub fn pictures() -> (Option<(u16, u16)>, Vec<Event>) {
    use crossterm::event::{self, KeyCode, KeyEventKind};
    use std::io::Write;
    use std::time::{Duration, Instant};
    let mut o = std::io::stdout();
    let waiting = |t: Duration| event::poll(t).unwrap_or(false);
    // every terminal answers the second question, so the wait ends with it
    if o.write_all(b"\x1b[16t\x1b[c").and_then(|_| o.flush()).is_err() {
        return (None, vec![]);
    }
    let (mut said, mut other, mut within, end) = (String::new(), vec![], false, Instant::now() + Duration::from_millis(400));
    while !said.ends_with('c') && waiting(end.saturating_duration_since(Instant::now())) {
        let Ok(e) = event::read() else { break };
        match &e {
            Event::Key(k) if k.kind == KeyEventKind::Release => {}
            Event::Key(k) if k.code == KeyCode::Esc => {}
            // an answer comes as if it was typed, but without its first character: a Windows console has no key for it
            Event::Key(k) if k.code == KeyCode::Char('[') => {
                said.push_str("\x1b[");
                within = true;
            }
            Event::Key(k) if within => {
                if let KeyCode::Char(c) = k.code {
                    said.push(c);
                    within = !c.is_ascii_alphabetic();
                }
            }
            _ => other.push(e),
        }
    }
    (understood(&said), other)
}
/// Other systems' terminals answer through another way that isn't read yet: there the eye is made of text.
#[cfg(not(windows))]
pub fn pictures() -> (Option<(u16, u16)>, Vec<Event>) {
    (None, vec![])
}

/// `ESC [ ? 61 ; 4 ; … c`: the 4 stands for Sixel. `ESC [ 6 ; height ; width t`: the size of a character.
#[cfg_attr(not(windows), allow(dead_code))]
fn understood(said: &str) -> Option<(u16, u16)> {
    let mut parts = said.split("\x1b[");
    let can = parts.clone().any(|p| p.strip_prefix('?').and_then(|p| p.strip_suffix('c')).is_some_and(|p| p.split(';').skip(1).any(|n| n == "4")));
    let cell = parts.find_map(|p| {
        let mut n = p.strip_suffix('t')?.split(';').map(|n| n.parse::<u16>().unwrap_or(0));
        (n.next() == Some(6)).then(|| (n.next(), n.next()))
    });
    let (h, w) = match cell { Some((Some(h), Some(w))) if (8..=64).contains(&h) && (4..=40).contains(&w) => (h, w), _ => (20, 10) };
    can.then_some((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_only_where_the_terminal_says_so() {
        assert_eq!(understood("\x1b[6;20;10t\x1b[?61;4;6;7;14;21;22;23;24;28;32;42;52c"), Some((10, 20)), "Windows Terminal");
        assert_eq!(understood("\x1b[?61;4;6c"), Some((10, 20)), "the size that Sixel was made for");
        assert_eq!(understood("\x1b[6;20;10t\x1b[?61;6;7;14;21;22;42c"), None);
        assert_eq!((understood("\x1b[?4c"), understood(""), understood("\x1b")), (None, None, None));
    }

    #[test]
    fn respects_what_you_and_the_terminal_say() {
        let with = |list: &'static [(&str, &str)]| move |k: &str| list.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
        let usual = decide(Wish::default(), true, true, true, with(&[("TERM", "xterm-256color"), ("COLORTERM", "truecolor"), ("LANG", "en_US.UTF-8")]), false);
        assert!(usual.depth == Depth::True && usual.unicode && usual.motion && usual.live);
        let no = decide(Wish::default(), true, true, true, with(&[("NO_COLOR", "1"), ("COLORTERM", "truecolor"), ("LANG", "C.UTF-8")]), false);
        assert!(no.depth == Depth::None && no.live, "without colour, everything else stays");
        let pipe = decide(Wish::default(), false, true, true, with(&[("COLORTERM", "truecolor")]), false);
        assert!(pipe.depth == Depth::Bare && !pipe.motion && !pipe.live);
        let dumb = decide(Wish::default(), true, true, true, with(&[("TERM", "dumb")]), false);
        assert!(!dumb.live && dumb.depth == Depth::Bare);
        assert!(!decide(Wish::default(), true, true, true, with(&[]), true).motion, "Windows is set to show no animations");
        let ci = decide(Wish { ascii: true, ..Wish::default() }, true, true, true, with(&[("CI", "true"), ("LANG", "C.UTF-8")]), false);
        assert!(!ci.motion && !ci.unicode);
    }
}
