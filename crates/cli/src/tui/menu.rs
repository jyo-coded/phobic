//! Lists to choose from, and a line to fill in. Everything that can be chosen looks and works the same.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::app::App;
use super::editor::Editor;
use super::style::{width_of, Ink, Line, Style};
use super::themes::Look;

#[derive(Clone, Default)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub value: String,
    pub about: String,
    /// The present choice
    pub on: bool,
    /// A title between rows
    pub head: bool,
    /// Colours to show behind the name
    pub swatch: Vec<Ink>,
}

impl Row {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Row {
        Row { id: id.into(), name: name.into(), ..Row::default() }
    }
    pub fn head(name: &str) -> Row {
        Row { name: name.into(), head: true, ..Row::default() }
    }
    pub fn value(mut self, v: impl Into<String>) -> Row {
        self.value = v.into();
        self
    }
    pub fn about(mut self, t: impl Into<String>) -> Row {
        self.about = t.into();
        self
    }
    pub fn on(mut self, on: bool) -> Row {
        self.on = on;
        self
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    Enter,
    /// Right or space: the next value, or more to do with it
    Next,
    Back,
    /// The mark came here
    Look,
}

pub enum Then {
    Close,
    Stay,
    Rows(Vec<Row>),
}

type Pick = Box<dyn FnMut(&mut App, &Row, Press) -> Then>;

pub struct Menu {
    pub title: String,
    pub about: Vec<Line>,
    pub rows: Vec<Row>,
    pub at: usize,
    words: String,
    /// Letters narrow the list down
    filter: bool,
    pub keys: &'static str,
    pick: Option<Pick>,
    leave: Option<Box<dyn FnOnce(&mut App)>>,
}

impl Menu {
    pub fn new(title: impl Into<String>, rows: Vec<Row>, pick: impl FnMut(&mut App, &Row, Press) -> Then + 'static) -> Menu {
        let mut m = Menu { title: title.into(), about: vec![], rows, at: 0, words: String::new(), filter: false, keys: "Enter choose · Esc close", pick: Some(Box::new(pick)), leave: None };
        m.at = m.rows.iter().position(|r| r.on && !r.head).or_else(|| m.rows.iter().position(|r| !r.head)).unwrap_or(0);
        m
    }
    pub fn about(mut self, lines: Vec<Line>) -> Menu {
        self.about = lines;
        self
    }
    pub fn filter(mut self) -> Menu {
        self.filter = true;
        self
    }
    pub fn keys(mut self, keys: &'static str) -> Menu {
        self.keys = keys;
        self
    }
    /// When it is closed without a choice
    pub fn leave(mut self, f: impl FnOnce(&mut App) + 'static) -> Menu {
        self.leave = Some(Box::new(f));
        self
    }

    fn visible(&self) -> Vec<usize> {
        let w = self.words.to_lowercase();
        let parts: Vec<&str> = w.split_whitespace().collect();
        let fits = |r: &Row| parts.is_empty() || (!r.head && { let t = format!("{} {} {}", r.name, r.value, r.about).to_lowercase(); parts.iter().all(|p| t.contains(p)) });
        (0..self.rows.len()).filter(|i| fits(&self.rows[*i])).collect()
    }
    fn step(&mut self, by: isize) {
        let seen: Vec<usize> = self.visible().into_iter().filter(|i| !self.rows[*i].head).collect();
        if seen.is_empty() {
            return;
        }
        let now = seen.iter().position(|i| *i == self.at);
        let to = match now {
            Some(n) if by.abs() == 1 => (n as isize + by).rem_euclid(seen.len() as isize),
            Some(n) => (n as isize + by).clamp(0, seen.len() as isize - 1),
            None => 0,
        };
        self.at = seen[to as usize];
    }

    pub fn draw(&self, width: usize, most: usize, look: &Look) -> (Vec<Line>, Option<(usize, usize)>) {
        let rule = look.s(look.line);
        let title = Line::of("── ", rule).add(format!("{} ", self.title), look.s(look.accent).bold());
        let gap = width.saturating_sub(title.width());
        let mut out = vec![title.add("─".repeat(gap), rule)];
        let mut cursor = None;
        for l in &self.about {
            out.extend(l.wrap(width, 2));
        }
        if self.filter {
            cursor = Some((out.len(), 2 + width_of(&self.words)));
            out.push(Line::of("/ ", look.s(look.accent)).add(if self.words.is_empty() { "type to narrow it down".to_string() } else { self.words.clone() }, if self.words.is_empty() { look.dim() } else { look.text() }));
        }
        let seen = self.visible();
        let room = most.saturating_sub(out.len() + 2).max(3);
        let here = seen.iter().position(|i| *i == self.at).unwrap_or(0);
        let from = if seen.len() <= room { 0 } else { here.saturating_sub(room / 2).min(seen.len() - room) };
        // names in one column, unless one is very long
        let wide = seen.iter().map(|i| width_of(&self.rows[*i].name)).max().unwrap_or(0).min(width / 2).min(44);
        for i in seen.iter().skip(from).take(room) {
            let r = &self.rows[*i];
            if r.head {
                out.push(Line::of(format!("  {}", r.name), look.dim().bold()));
                continue;
            }
            let here = *i == self.at;
            let name = if here { look.strong() } else { look.text() };
            let mut l = Line::of(if here { "› " } else { "  " }, look.s(look.accent).bold()).add(if r.on { "● " } else { "  " }, look.s(look.ok));
            l = l.join(Line::of(r.name.clone(), name).fill(wide, Style::default())).add("  ", Style::default());
            for c in &r.swatch {
                l = l.add("██", Style::new(*c));
            }
            let value = match r.value.as_str() { "on" => look.s(look.ok), "off" => look.dim(), _ => look.s(look.accent) };
            l = l.add(r.value.clone(), value);
            if !r.about.is_empty() {
                l = l.add(if r.value.is_empty() && r.swatch.is_empty() { "" } else { "  " }, Style::default()).add(r.about.clone(), look.dim());
            }
            out.push(l.cut(width));
        }
        if seen.is_empty() {
            out.push(Line::of("    nothing fits", look.dim()));
        }
        let more = if seen.len() > room { format!("{} of {} · ", here + 1, seen.len()) } else { String::new() };
        out.push(Line::of(format!("  {more}↑↓ move · {}", self.keys), look.dim()).cut(width));
        (out, cursor)
    }
}

/// A line to fill in
pub struct Form {
    pub title: String,
    pub about: Vec<Line>,
    pub text: Editor,
    pub hint: String,
    done: Option<Box<dyn FnOnce(&mut App, String)>>,
}

impl Form {
    pub fn new(title: impl Into<String>, start: &str, hint: impl Into<String>, done: impl FnOnce(&mut App, String) + 'static) -> Form {
        let mut text = Editor::default();
        text.set(start);
        Form { title: title.into(), about: vec![], text, hint: hint.into(), done: Some(Box::new(done)) }
    }
    pub fn about(mut self, lines: Vec<Line>) -> Form {
        self.about = lines;
        self
    }
    pub fn draw(&self, width: usize, look: &Look) -> (Vec<Line>, Option<(usize, usize)>) {
        let rule = look.s(look.line);
        let title = Line::of("── ", rule).add(format!("{} ", self.title), look.s(look.accent).bold());
        let gap = width.saturating_sub(title.width());
        let mut out = vec![title.add("─".repeat(gap), rule)];
        for l in &self.about {
            out.extend(l.wrap(width, 2));
        }
        let (lines, (row, col)) = self.text.lines(width - 3);
        let cursor = (out.len() + row, 2 + col);
        for (i, l) in lines.iter().enumerate() {
            let mark = Line::of(if i == 0 { "› " } else { "  " }, look.s(look.accent).bold());
            out.push(if self.text.is_empty() { mark.add(self.hint.clone(), look.dim()) } else { mark.add(l.clone(), look.text()) });
        }
        out.push(Line::of("  Enter accept · Esc back", look.dim()));
        (out, Some(cursor))
    }
}

impl App {
    /// Keys while a list is open. The list is taken out while its own code runs, so that it can open another one.
    pub fn menu_key(&mut self, k: KeyEvent) {
        let Some(mut m) = self.menu.take() else { return };
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let before = m.at;
        let press = match k.code {
            KeyCode::Esc => None,
            KeyCode::Char('c') if ctrl => None,
            KeyCode::Up | KeyCode::BackTab => { m.step(-1); Some(Press::Look) }
            KeyCode::Down | KeyCode::Tab => { m.step(1); Some(Press::Look) }
            KeyCode::PageUp => { m.step(-8); Some(Press::Look) }
            KeyCode::PageDown => { m.step(8); Some(Press::Look) }
            KeyCode::Home => { m.step(-9999); Some(Press::Look) }
            KeyCode::End => { m.step(9999); Some(Press::Look) }
            KeyCode::Enter => Some(Press::Enter),
            KeyCode::Right => Some(Press::Next),
            KeyCode::Left => Some(Press::Back),
            KeyCode::Char(' ') if !m.filter => Some(Press::Next),
            KeyCode::Char('j') if !m.filter => { m.step(1); Some(Press::Look) }
            KeyCode::Char('k') if !m.filter => { m.step(-1); Some(Press::Look) }
            KeyCode::Char('q') if !m.filter => None,
            KeyCode::Backspace if m.filter => { m.words.pop(); m.settle(); Some(Press::Look) }
            KeyCode::Char(c) if m.filter && !ctrl => { m.words.push(c); m.settle(); Some(Press::Look) }
            _ => { self.menu = Some(m); return; }
        };
        let Some(press) = press else {
            if let Some(f) = m.leave.take() {
                f(self);
            }
            return;
        };
        let row = m.rows.get(m.at).filter(|r| !r.head).cloned();
        let seen = m.visible().contains(&m.at);
        let then = match row {
            Some(row) if seen && !(press == Press::Look && m.at == before) => {
                let mut pick = m.pick.take().unwrap();
                let t = pick(self, &row, press);
                m.pick = Some(pick);
                t
            }
            _ => Then::Stay,
        };
        match then {
            Then::Close => {}
            // it may have opened something else in the meantime: that stays
            _ if self.menu.is_some() || self.form.is_some() => {}
            Then::Stay => self.menu = Some(m),
            Then::Rows(rows) => {
                m.at = m.at.min(rows.len().saturating_sub(1));
                m.rows = rows;
                self.menu = Some(m);
            }
        }
    }

    pub fn form_key(&mut self, k: KeyEvent) {
        let Some(mut f) = self.form.take() else { return };
        match k.code {
            KeyCode::Esc => {}
            KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => {}
            KeyCode::Enter => {
                let t = f.text.text();
                if let Some(d) = f.done.take() {
                    d(self, t.trim().to_string());
                }
            }
            _ => {
                f.text.key(k, self.screen.room().saturating_sub(3));
                self.form = Some(f);
            }
        }
    }

    /// A question with yes and no.
    pub fn confirm(&mut self, title: impl Into<String>, about: Vec<Line>, yes: &str, then: impl FnOnce(&mut App) + 'static) {
        let mut then = Some(then);
        let rows = vec![Row::new("no", "No"), Row::new("yes", yes)];
        self.menu = Some(Menu::new(title, rows, move |a, r, p| {
            if p != Press::Enter {
                return Then::Stay;
            }
            if r.id == "yes" {
                if let Some(t) = then.take() {
                    t(a);
                }
            }
            Then::Close
        })
        .about(about));
    }
}

impl Menu {
    /// After the words changed: the mark goes to the first row that is left.
    fn settle(&mut self) {
        let seen = self.visible();
        if !seen.contains(&self.at) || self.rows[self.at].head {
            self.at = seen.into_iter().find(|i| !self.rows[*i].head).unwrap_or(self.at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_over_titles_and_narrows_down() {
        let rows = vec![Row::head("A"), Row::new("1", "one"), Row::new("2", "two"), Row::head("B"), Row::new("3", "three").about("drei")];
        let mut m = Menu::new("t", rows, |_, _, _| Then::Stay).filter();
        assert_eq!(m.at, 1);
        m.step(1);
        m.step(1);
        assert_eq!(m.at, 4, "the title is stepped over");
        m.step(1);
        assert_eq!(m.at, 1, "and round again");
        m.words = "drei".into();
        m.settle();
        assert_eq!((m.visible(), m.at), (vec![4], 4));
        let (l, cursor) = m.draw(40, 12, &Look::terminal(false));
        assert!(l.iter().all(|l| l.width() <= 40) && cursor == Some((1, 6)));
    }
}
