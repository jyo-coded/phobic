//! Styled text: what a line is, how wide it is, how it wraps, and how it is written for this terminal.
//!
//! All text ends up in `write`, which lets no control character through. What a model, a file or a program prints can
//! therefore never move the cursor, change a title or repaint a question of the guard.

use unicode_width::UnicodeWidthChar;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Ink {
    #[default]
    Plain,
    Rgb(u8, u8, u8),
    /// One of the sixteen colours of your terminal
    Ansi(u8),
}

/// How many colours the terminal can show
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Debug)]
pub enum Depth {
    /// Nothing but text: a pipe, a file, a terminal that knows no more
    Bare,
    /// No colours, but bold and the like
    None,
    Basic,
    Many,
    True,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Style {
    pub fg: Ink,
    pub bg: Ink,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub reverse: bool,
}

impl Style {
    pub const fn new(fg: Ink) -> Style {
        Style { fg, bg: Ink::Plain, bold: false, dim: false, italic: false, underline: false, strike: false, reverse: false }
    }
    pub const fn bold(mut self) -> Style {
        self.bold = true;
        self
    }
    pub const fn italic(mut self) -> Style {
        self.italic = true;
        self
    }
    pub const fn underline(mut self) -> Style {
        self.underline = true;
        self
    }
    pub const fn reverse(mut self) -> Style {
        self.reverse = true;
        self
    }
    pub const fn strike(mut self) -> Style {
        self.strike = true;
        self
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Line(pub Vec<(String, Style)>);

pub fn width_of(text: &str) -> usize {
    text.chars().map(|c| c.width().unwrap_or(0)).sum()
}

impl Line {
    pub fn new() -> Line {
        Line::default()
    }
    pub fn of(text: impl Into<String>, style: Style) -> Line {
        Line::new().add(text, style)
    }
    pub fn add(mut self, text: impl Into<String>, style: Style) -> Line {
        self.push(text, style);
        self
    }
    pub fn push(&mut self, text: impl Into<String>, style: Style) {
        let text = text.into();
        if text.is_empty() {
            return;
        }
        match self.0.last_mut() {
            Some((t, s)) if *s == style => t.push_str(&text),
            _ => self.0.push((text, style)),
        }
    }
    pub fn join(mut self, other: Line) -> Line {
        for (t, s) in other.0 {
            self.push(t, s);
        }
        self
    }
    pub fn width(&self) -> usize {
        self.0.iter().map(|(t, _)| width_of(t)).sum()
    }
    pub fn text(&self) -> String {
        self.0.iter().map(|(t, _)| t.as_str()).collect()
    }
    /// At most this wide; a cut end is marked.
    /// What comes after the first `width` columns
    pub fn skip(&self, width: usize) -> Line {
        let (mut out, mut left) = (Line::new(), width);
        for (text, style) in &self.0 {
            let from = text.char_indices().find(|(_, c)| { let w = c.width().unwrap_or(0); if left >= w { left -= w; left == 0 && w == 0 } else { true } }).map(|(i, _)| i);
            if let Some(i) = from {
                left = 0;
                out.push(text[i..].to_string(), *style);
            }
        }
        out
    }
    pub fn cut(self, width: usize) -> Line {
        if self.width() <= width {
            return self;
        }
        let (mut out, mut left) = (Line::new(), width.saturating_sub(1));
        for (text, style) in self.0 {
            let mut part = String::new();
            let mut full = false;
            for c in text.chars() {
                let w = c.width().unwrap_or(0);
                if w > left {
                    full = true;
                    break;
                }
                left -= w;
                part.push(c);
            }
            out.push(part, style);
            if full {
                if width > 0 {
                    out.push("…", style);
                }
                break;
            }
        }
        out
    }
    /// Exactly this wide.
    pub fn fill(self, width: usize, style: Style) -> Line {
        let l = self.cut(width);
        let gap = width.saturating_sub(l.width());
        l.add(" ".repeat(gap), style)
    }
    /// Text on the left, text on the right, and room between them.
    pub fn apart(self, right: Line, width: usize, style: Style) -> Line {
        let room = width.saturating_sub(right.width() + 1);
        let l = self.cut(room);
        let gap = width.saturating_sub(l.width() + right.width());
        l.add(" ".repeat(gap), style).join(right)
    }
    /// Breaks at spaces and goes on below where the line began.
    pub fn wrap_in(&self, width: usize) -> Vec<Line> {
        let text = self.text();
        self.wrap(width, (text.len() - text.trim_start().len()).min(width / 3))
    }
    /// Breaks at spaces. Lines after the first start with `hang` spaces.
    pub fn wrap(&self, width: usize, hang: usize) -> Vec<Line> {
        let width = width.max(hang + 4);
        if self.width() <= width {
            return vec![self.clone()];
        }
        let cells: Vec<(char, Style)> = self.0.iter().flat_map(|(t, s)| t.chars().map(|c| (c, *s))).collect();
        let (mut out, mut at, mut first) = (Vec::new(), 0, true);
        while at < cells.len() {
            let room = if first { width } else { width - hang };
            let (mut end, mut used, mut space) = (at, 0, None);
            while end < cells.len() {
                let w = cells[end].0.width().unwrap_or(0);
                if used + w > room {
                    break;
                }
                used += w;
                if cells[end].0 == ' ' {
                    space = Some(end);
                }
                end += 1;
            }
            let stop = if end == cells.len() || cells[end].0 == ' ' { end } else { space.filter(|s| *s > at).unwrap_or(end.max(at + 1)) };
            let mut l = if first { Line::new() } else { Line::of(" ".repeat(hang), Style::default()) };
            for (c, s) in &cells[at..stop] {
                l.push(c.to_string(), *s);
            }
            out.push(l);
            at = stop;
            // the space at the break is not shown
            while at < cells.len() && cells[at].0 == ' ' {
                at += 1;
            }
            first = false;
        }
        out
    }
}

/// What to write instead on a terminal that only has ASCII. One character for one, so nothing moves.
fn plain(c: char) -> char {
    match c {
        _ if c.is_ascii() => c,
        '─' | '━' | '−' | '–' | '—' | '▔' | '‾' => '-',
        '│' | '┃' | '▏' | '▎' | '┊' => '|',
        '╭' | '╮' | '╰' | '╯' | '┌' | '┐' | '└' | '┘' | '├' | '┤' | '┬' | '┴' | '┼' => '+',
        '›' | '▸' | '→' | '❯' => '>',
        '‹' | '◂' | '←' => '<',
        '•' | '●' | '◆' | '✻' | '★' => '*',
        '○' | '◇' | '◉' => 'o',
        '…' | '·' => '.',
        '✓' => '+',
        '×' => 'x',
        '↔' => '=',
        '↵' => '/',
        '↑' => '^',
        '↓' => 'v',
        '█' | '▓' | '▇' | '▆' | '▀' | '▄' | '▅' => '#',
        '▒' | '▃' => '=',
        '░' | '▂' => ':',
        '▁' => '_',
        '\u{2800}'..='\u{28ff}' => if c as u32 & 0b0001_1011 != 0 { '-' } else { '_' },
        '“' | '”' => '"',
        '‘' | '’' => '\'',
        '\u{a0}' => ' ',
        _ => '?',
    }
}

fn near256(r: u8, g: u8, b: u8) -> u8 {
    let step = |v: u8| if v < 48 { 0 } else if v < 115 { 1 } else { (v - 35) / 40 };
    let level = |i: u8| if i == 0 { 0i32 } else { 55 + 40 * i as i32 };
    let far = |x: (i32, i32, i32)| (x.0 - r as i32).pow(2) + (x.1 - g as i32).pow(2) + (x.2 - b as i32).pow(2);
    let (i, j, k) = (step(r), step(g), step(b));
    let grey = ((r as u32 + g as u32 + b as u32) / 3) as i32;
    let n = ((grey - 3) / 10).clamp(0, 23);
    let v = 8 + 10 * n;
    if far((v, v, v)) < far((level(i), level(j), level(k))) { 232 + n as u8 } else { 16 + 36 * i + 6 * j + k }
}

fn near16(r: u8, g: u8, b: u8) -> u8 {
    let (max, min) = (r.max(g).max(b) as i32, r.min(g).min(b) as i32);
    if max - min < 40 {
        return if max > 200 { 15 } else if max > 130 { 7 } else if max > 60 { 8 } else { 0 };
    }
    let on = |v: u8| (v as i32 - min) * 2 > max - min;
    (on(r) as u8) | (on(g) as u8) << 1 | (on(b) as u8) << 2 | if max > 170 { 8 } else { 0 }
}

fn ink(out: &mut String, i: Ink, depth: Depth, back: bool) {
    use std::fmt::Write;
    let base = if back { 48 } else { 38 };
    let basic = |out: &mut String, n: u8| {
        let _ = write!(out, ";{}", if n < 8 { 30 + n as u32 } else { 82 + n as u32 } + if back { 10 } else { 0 });
    };
    match (i, depth) {
        (Ink::Plain, _) | (_, Depth::Bare | Depth::None) => {}
        (Ink::Ansi(n), _) => basic(out, n),
        (Ink::Rgb(r, g, b), Depth::True) => drop(write!(out, ";{base};2;{r};{g};{b}")),
        (Ink::Rgb(r, g, b), Depth::Many) => drop(write!(out, ";{base};5;{}", near256(r, g, b))),
        (Ink::Rgb(r, g, b), Depth::Basic) => basic(out, near16(r, g, b)),
    }
}

/// Writes a line with everything this terminal can show. Nothing that controls a terminal gets out of `text`.
pub fn write(out: &mut String, line: &Line, depth: Depth, unicode: bool) {
    let mut styled = false;
    for (text, s) in &line.0 {
        // without colours the weights stay, so that the structure can still be seen
        if depth > Depth::Bare && (*s != Style::default() || styled) {
            out.push_str("\x1b[0");
            for (on, code) in [(s.bold, ";1"), (s.dim, ";2"), (s.italic, ";3"), (s.underline, ";4"), (s.reverse, ";7"), (s.strike, ";9")] {
                if on {
                    out.push_str(code);
                }
            }
            ink(out, s.fg, depth, false);
            ink(out, s.bg, depth, true);
            out.push('m');
            styled = *s != Style::default();
        }
        for c in text.chars() {
            match c {
                '\t' => out.push_str("    "),
                // control characters, and those that turn the direction of text around
                c if (c as u32) < 0x20 || (0x7f..0xa0).contains(&(c as u32)) || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') => {}
                c if unicode => out.push(c),
                c => out.push(plain(c)),
            }
        }
    }
    if styled {
        out.push_str("\x1b[0m");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_in_a_text_controls_the_terminal() {
        let mut out = String::new();
        write(&mut out, &Line::of("a\x1b]0;evil\x07b\x1b[2J\r\u{202e}c\u{9b}d", Style::default()), Depth::True, true);
        assert_eq!(out, "a]0;evilb[2Jcd");
    }

    #[test]
    fn wraps_at_spaces_and_keeps_styles() {
        let b = Style::default().bold();
        let l = Line::of("one two ", Style::default()).add("three four", b);
        let w = l.wrap(9, 2);
        assert_eq!(w.iter().map(Line::text).collect::<Vec<_>>(), ["one two", "  three", "  four"]);
        assert_eq!(w[1].0.last().unwrap().1, b);
        // a word longer than the line is broken, and nothing is lost
        let long = Line::of("x".repeat(25), Style::default()).wrap(10, 0);
        assert_eq!(long.iter().map(Line::width).sum::<usize>(), 25);
        assert!(long.iter().all(|l| l.width() <= 10));
    }

    #[test]
    fn colours_fit_the_terminal() {
        let l = Line::of("x", Style::new(Ink::Rgb(255, 120, 40)));
        let show = |d| { let mut o = String::new(); write(&mut o, &l, d, true); o };
        assert_eq!((show(Depth::Bare).as_str(), show(Depth::None).as_str()), ("x", "\x1b[0mx\x1b[0m"));
        assert!(show(Depth::True).contains("38;2;255;120;40") && show(Depth::Many).contains("38;5;") && show(Depth::Basic).contains(";91"));
    }

    #[test]
    fn cuts_and_fills_wide_characters() {
        let l = Line::of("漢字漢字", Style::default());
        assert_eq!(l.clone().cut(5).width(), 5);
        assert_eq!(l.fill(12, Style::default()).width(), 12);
    }
}
