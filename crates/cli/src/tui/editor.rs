//! The line you type in: several lines if you like, with the usual keys, earlier messages, and files mentioned with @.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unicode_width::UnicodeWidthChar;

#[derive(Default)]
pub struct Editor {
    text: Vec<char>,
    at: usize,
    /// Earlier messages, oldest first
    pub past: Vec<String>,
    /// Which of them is shown, and what you had typed before
    back: Option<(usize, Vec<char>)>,
    cut: Vec<char>,
}

#[derive(PartialEq, Debug)]
pub enum Did {
    Nothing,
    Changed,
    Moved,
}

impl Editor {
    pub fn text(&self) -> String {
        self.text.iter().collect()
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
    pub fn set(&mut self, text: &str) {
        self.text = text.chars().filter(|c| *c == '\n' || !c.is_control()).collect();
        (self.at, self.back) = (self.text.len(), None);
    }
    /// Takes the text out, and remembers it.
    pub fn take(&mut self) -> String {
        let t = self.text();
        if !t.trim().is_empty() && self.past.last() != Some(&t) {
            self.past.push(t.clone());
        }
        self.set("");
        t
    }
    pub fn insert(&mut self, text: &str) {
        let new: Vec<char> = text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ").chars().filter(|c| *c == '\n' || !c.is_control()).collect();
        let n = new.len();
        self.text.splice(self.at..self.at, new);
        self.at += n;
        self.back = None;
    }
    /// The word the cursor is at the end of, from the last space: for completion
    pub fn word(&self) -> String {
        let from = self.text[..self.at].iter().rposition(|c| c.is_whitespace()).map(|i| i + 1).unwrap_or(0);
        self.text[from..self.at].iter().collect()
    }
    pub fn replace_word(&mut self, with: &str) {
        let n = self.word().chars().count();
        self.text.drain(self.at - n..self.at);
        self.at -= n;
        self.insert(with);
    }
    /// Everything before the cursor
    pub fn before(&self) -> String {
        self.text[..self.at].iter().collect()
    }
    pub fn at_end(&self) -> bool {
        self.at == self.text.len()
    }

    fn word_left(&self) -> usize {
        let mut i = self.at;
        while i > 0 && !self.text[i - 1].is_alphanumeric() {
            i -= 1;
        }
        while i > 0 && self.text[i - 1].is_alphanumeric() {
            i -= 1;
        }
        i
    }
    fn word_right(&self) -> usize {
        let mut i = self.at;
        while i < self.text.len() && !self.text[i].is_alphanumeric() {
            i += 1;
        }
        while i < self.text.len() && self.text[i].is_alphanumeric() {
            i += 1;
        }
        i
    }
    fn line_start(&self) -> usize {
        self.text[..self.at].iter().rposition(|c| *c == '\n').map(|i| i + 1).unwrap_or(0)
    }
    fn line_end(&self) -> usize {
        self.text[self.at..].iter().position(|c| *c == '\n').map(|i| self.at + i).unwrap_or(self.text.len())
    }
    fn remove(&mut self, from: usize, to: usize, keep: bool) -> Did {
        if from >= to {
            return Did::Nothing;
        }
        let gone: Vec<char> = self.text.drain(from..to).collect();
        if keep {
            self.cut = gone;
        }
        (self.at, self.back) = (from, None);
        Did::Changed
    }
    fn go(&mut self, to: usize) -> Did {
        if to == self.at { Did::Nothing } else { self.at = to; Did::Moved }
    }

    /// Where every character is when the text is this wide: the line it is in and its column. One more for the end.
    fn places(&self, width: usize) -> Vec<(usize, usize)> {
        let (mut row, mut col, mut out) = (0, 0, Vec::with_capacity(self.text.len() + 1));
        for c in &self.text {
            let w = c.width().unwrap_or(0);
            if *c != '\n' && col + w > width {
                (row, col) = (row + 1, 0);
            }
            out.push((row, col));
            if *c == '\n' { (row, col) = (row + 1, 0) } else { col += w }
        }
        if col >= width {
            (row, col) = (row + 1, 0);
        }
        out.push((row, col));
        out
    }
    /// The lines as they are shown, and where the cursor is.
    pub fn lines(&self, width: usize) -> (Vec<String>, (usize, usize)) {
        let places = self.places(width.max(4));
        let mut lines = vec![String::new(); places.last().unwrap().0 + 1];
        for (c, (row, _)) in self.text.iter().zip(&places) {
            if *c != '\n' {
                lines[*row].push(*c);
            }
        }
        (lines, places[self.at])
    }
    fn vertical(&mut self, width: usize, down: bool) -> bool {
        let places = self.places(width.max(4));
        let (row, col) = places[self.at];
        let goal = if down { row + 1 } else { row.wrapping_sub(1) };
        let best = places.iter().enumerate().filter(|(_, p)| p.0 == goal).min_by_key(|(_, p)| p.1.abs_diff(col)).map(|(i, _)| i);
        if let Some(i) = best {
            self.at = i;
        }
        best.is_some()
    }
    fn history(&mut self, older: bool) -> Did {
        let (i, mine) = match self.back.take() {
            Some(b) => b,
            None if older => (self.past.len(), self.text.clone()),
            None => return Did::Nothing,
        };
        let next = if older { i.checked_sub(1) } else { Some(i + 1) };
        match next {
            Some(n) if n < self.past.len() => {
                self.set(&self.past[n].clone());
                self.back = Some((n, mine));
            }
            Some(_) => {
                self.text = mine;
                self.at = self.text.len();
            }
            None => {
                self.back = Some((i, mine));
                return Did::Nothing;
            }
        }
        Did::Changed
    }

    /// A key that edits. Enter, Esc, Tab and the like belong to whoever owns this.
    pub fn key(&mut self, k: KeyEvent, width: usize) -> Did {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        match k.code {
            // AltGr arrives as Ctrl+Alt: it writes characters such as @ and \ on many keyboards
            KeyCode::Char(c) if !ctrl && !alt || ctrl && alt && !c.is_ascii_alphabetic() => {
                self.insert(&c.to_string());
                Did::Changed
            }
            KeyCode::Char('a') if ctrl => self.go(self.line_start()),
            KeyCode::Char('e') if ctrl => self.go(self.line_end()),
            KeyCode::Char('b') if ctrl => self.go(self.at.saturating_sub(1)),
            KeyCode::Char('f') if ctrl => self.go((self.at + 1).min(self.text.len())),
            KeyCode::Char('b') if alt => self.go(self.word_left()),
            KeyCode::Char('f') if alt => self.go(self.word_right()),
            KeyCode::Char('u') if ctrl => self.remove(self.line_start(), self.at, true),
            KeyCode::Char('k') if ctrl => self.remove(self.at, self.line_end().max(self.at + 1).min(self.text.len()), true),
            KeyCode::Char('w') if ctrl => self.remove(self.word_left(), self.at, true),
            KeyCode::Char('d') if alt => self.remove(self.at, self.word_right(), true),
            KeyCode::Char('y') if ctrl => {
                let t: String = self.cut.iter().collect();
                self.insert(&t);
                Did::Changed
            }
            KeyCode::Char('j') if ctrl => {
                self.insert("\n");
                Did::Changed
            }
            KeyCode::Char('h') if ctrl => self.remove(self.word_left(), self.at, false),
            KeyCode::Backspace if ctrl || alt => self.remove(self.word_left(), self.at, false),
            KeyCode::Backspace => self.remove(self.at.saturating_sub(1), self.at, false),
            KeyCode::Delete if ctrl => self.remove(self.at, self.word_right(), false),
            KeyCode::Delete => self.remove(self.at, (self.at + 1).min(self.text.len()), false),
            KeyCode::Left if ctrl || alt => self.go(self.word_left()),
            KeyCode::Right if ctrl || alt => self.go(self.word_right()),
            KeyCode::Left => self.go(self.at.saturating_sub(1)),
            KeyCode::Right => self.go((self.at + 1).min(self.text.len())),
            KeyCode::Home if ctrl => self.go(0),
            KeyCode::End if ctrl => self.go(self.text.len()),
            KeyCode::Home => self.go(self.line_start()),
            KeyCode::End => self.go(self.line_end()),
            KeyCode::Up | KeyCode::Down => {
                let down = k.code == KeyCode::Down;
                if self.back.is_none() && self.vertical(width, down) { Did::Moved } else { self.history(!down) }
            }
            _ => Did::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(e: &mut Editor, code: KeyCode, m: KeyModifiers) -> Did {
        e.key(KeyEvent::new(code, m), 20)
    }
    const NO: KeyModifiers = KeyModifiers::NONE;
    const CTRL: KeyModifiers = KeyModifiers::CONTROL;

    #[test]
    fn edits_words_and_lines() {
        let mut e = Editor::default();
        e.insert("fix the tests");
        press(&mut e, KeyCode::Char('w'), CTRL);
        assert_eq!(e.text(), "fix the ");
        press(&mut e, KeyCode::Char('y'), CTRL);
        press(&mut e, KeyCode::Home, NO);
        press(&mut e, KeyCode::Right, CTRL);
        e.insert("!");
        assert_eq!(e.text(), "fix! the tests");
        press(&mut e, KeyCode::Char('k'), CTRL);
        assert_eq!(e.text(), "fix!");
        // an accent or an emoji is one step, not several bytes
        e.set("né🦀");
        press(&mut e, KeyCode::Backspace, NO);
        press(&mut e, KeyCode::Backspace, NO);
        assert_eq!(e.text(), "n");
        // @ on a German keyboard
        e.key(KeyEvent::new(KeyCode::Char('@'), CTRL | KeyModifiers::ALT), 20);
        assert_eq!(e.text(), "n@");
    }

    #[test]
    fn earlier_messages_and_back_to_yours() {
        let mut e = Editor { past: vec!["one".into(), "two".into()], ..Editor::default() };
        e.insert("mine");
        for (code, want) in [(KeyCode::Up, "two"), (KeyCode::Up, "one"), (KeyCode::Up, "one"), (KeyCode::Down, "two"), (KeyCode::Down, "mine"), (KeyCode::Down, "mine")] {
            press(&mut e, code, NO);
            assert_eq!(e.text(), want);
        }
        e.set("a\nb");
        press(&mut e, KeyCode::Up, NO);
        assert_eq!((e.text().as_str(), e.at), ("a\nb", 1), "first it goes up in your own text");
    }

    #[test]
    fn wraps_and_knows_where_the_cursor_is() {
        let mut e = Editor::default();
        e.insert(&"x".repeat(25));
        let (l, at) = e.lines(10);
        assert_eq!((l.len(), at), (3, (2, 5)));
        e.set(&"x".repeat(10));
        assert_eq!(e.lines(10).1, (1, 0), "at the edge the cursor waits in the next line");
        e.set("漢漢漢");
        assert_eq!(e.lines(5).0, ["漢漢", "漢"]);
        e.insert("a\x1b[31mb\tc");
        assert_eq!(e.text(), "漢漢漢a[31mb    c");
    }

    #[test]
    fn completes_the_word_at_the_cursor() {
        let mut e = Editor::default();
        e.insert("look at @src/ma");
        assert_eq!(e.word(), "@src/ma");
        e.replace_word("@src/main.rs ");
        assert_eq!(e.text(), "look at @src/main.rs ");
    }
}
