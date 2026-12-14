//! The part of the terminal that moves. Finished lines are printed once and belong to your terminal from then on: you
//! scroll, select and copy them as usual. Below them is a small live area (the eye, the prompt, questions), of which
//! only the lines that changed are written again.

use std::collections::VecDeque;
use std::io::{self, Write};

use crossterm::{cursor, event, execute, terminal};

use super::caps::Caps;
use super::style::{self, Line};

/// A picture between the lines of the live area. The lines leave its place empty.
pub struct Picture<'a> {
    pub row: usize,
    pub col: usize,
    pub rows: usize,
    pub cols: usize,
    /// Another number, another picture
    pub id: u64,
    pub sixel: &'a str,
}

pub struct Screen {
    pub caps: Caps,
    pub width: usize,
    pub height: usize,
    shown: Vec<Line>,
    /// The picture that is there: line, column, lines, columns, which
    hung: Option<([usize; 4], u64)>,
    /// What was printed last, for drawing the window again when its size changes
    recent: VecDeque<Line>,
    /// Where the cursor is: line of the live area, column
    at: (usize, usize),
    out: String,
    /// Bytes written so far, for measuring
    pub written: u64,
    raw: bool,
}

const BEGIN: &str = "\x1b[?2026h\x1b[?25l"; // everything until END appears at once, where the terminal can do that
const END: &str = "\x1b[?2026l";

impl Screen {
    pub fn open(caps: Caps) -> io::Result<Screen> {
        let mut s = Screen { caps, width: 80, height: 24, shown: vec![], hung: None, recent: VecDeque::new(), at: (0, 0), out: String::new(), written: 0, raw: false };
        s.measure();
        terminal::enable_raw_mode()?;
        s.raw = true;
        execute!(io::stdout(), event::EnableBracketedPaste, event::EnableFocusChange)?;
        #[cfg(not(windows))]
        if matches!(terminal::supports_keyboard_enhancement(), Ok(true)) {
            execute!(io::stdout(), event::PushKeyboardEnhancementFlags(event::KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES))?;
        }
        // whatever goes wrong, your terminal works afterwards
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore();
            before(info);
        }));
        Ok(s)
    }

    pub fn measure(&mut self) {
        if let Ok((w, h)) = terminal::size() {
            (self.width, self.height) = ((w as usize).max(20), (h as usize).max(6));
        }
    }

    /// Lines may use this many columns. The last one stays free: writing there makes some terminals wrap
    pub fn room(&self) -> usize {
        self.width - 1
    }

    fn up(&mut self, rows: usize) {
        if rows > 0 {
            self.out.push_str(&format!("\x1b[{rows}A"));
        }
        self.out.push('\r');
    }

    fn put(&mut self, line: &Line) {
        style::write(&mut self.out, line, self.caps.depth, self.caps.unicode);
        self.out.push_str("\x1b[K");
    }

    /// Prints `above` for good and shows `live` below it. `cursor`: line and column in `live`, or none to hide it.
    pub fn frame(&mut self, above: &[Line], live: Vec<Line>, cursor: Option<(usize, usize)>, picture: Option<Picture>) -> io::Result<()> {
        let room = self.room();
        let mut live: Vec<Line> = live.into_iter().map(|l| l.cut(room)).collect();
        // it never gets taller than the window: the upper lines are the ones you can do without
        let extra = live.len().saturating_sub(self.height.saturating_sub(1));
        live.drain(..extra);
        let cursor = cursor.map(|(r, c)| (r.saturating_sub(extra), c.min(room)));
        let picture = picture.filter(|p| p.row >= extra && p.row - extra + p.rows < live.len() && p.col + p.cols <= room && !p.sixel.is_empty());
        let place = picture.as_ref().map(|p| [p.row - extra, p.col, p.rows, p.cols]);
        let same = self.hung == place.zip(picture.as_ref().map(|p| p.id));
        if above.is_empty() && live == self.shown && same && cursor.unwrap_or(self.at) == self.at {
            return Ok(());
        }
        self.out.clear();
        self.out.push_str(BEGIN);
        self.up(self.at.0);
        for l in above {
            // made for a wider window: nothing is cut away, it goes on in the next line
            for part in l.wrap(room, 0) {
                self.put(&part);
                self.out.push_str("\r\n");
            }
            self.recent.push_back(l.clone());
        }
        let extra = self.recent.len().saturating_sub(300);
        self.recent.drain(..extra);
        let all = !above.is_empty() || self.shown.is_empty();
        let before = self.hung.map(|h| h.0).filter(|_| !all);
        let stays = before.is_some() && before == place;
        let within = |p: Option<[usize; 4]>, i: usize| p.is_some_and(|p| (p[0]..p[0] + p[2]).contains(&i));
        let mut row = 0;
        for (i, l) in live.iter().enumerate() {
            // text takes a picture away that was there: where one has gone, the lines are written again
            if !all && self.shown.get(i) == Some(l) && (stays || !within(before, i)) {
                continue;
            }
            // go there: lines that exist are stepped over, new ones are made
            while row < i {
                self.out.push_str("\r\n");
                row += 1;
            }
            self.out.push('\r');
            if let (true, Some([_, col, _, cols])) = (stays && within(place, i), place) {
                // beside a picture that stays, only what is right of it
                self.out.push_str(&format!("\x1b[{}C", col + cols));
                self.put(&l.skip(col + cols));
            } else {
                self.put(l);
            }
        }
        let last = live.len().saturating_sub(1);
        if all || live.len() < self.shown.len() {
            while row < last {
                self.out.push_str("\r\n");
                row += 1;
            }
            // the end of the last line, then everything below it
            let w = live.last().map(Line::width).unwrap_or(0);
            self.out.push('\r');
            if w > 0 {
                self.out.push_str(&format!("\x1b[{w}C"));
            }
            self.out.push_str("\x1b[J");
        }
        if let (Some(p), Some([top, col, rows, cols]), false) = (&picture, place, stays && same) {
            match top.cmp(&row) {
                std::cmp::Ordering::Less => self.out.push_str(&format!("\x1b[{}A", row - top)),
                std::cmp::Ordering::Greater => self.out.push_str(&format!("\x1b[{}B", top - row)),
                _ => {}
            }
            self.out.push_str(&format!("\r\x1b[{col}C"));
            if stays {
                // the old one first: the new one is open in places
                for _ in 0..rows {
                    self.out.push_str(&format!("\x1b[{cols}X\x1b[B"));
                }
                self.out.push_str(&format!("\x1b[{rows}A"));
            }
            self.out.push_str("\x1b7");
            self.out.push_str(p.sixel);
            self.out.push_str("\x1b8");
            row = top;
        }
        self.hung = place.zip(picture.map(|p| p.id));
        let (r, c) = cursor.unwrap_or((row, 0));
        match r.cmp(&row) {
            std::cmp::Ordering::Less => self.out.push_str(&format!("\x1b[{}A", row - r)),
            std::cmp::Ordering::Greater => self.out.push_str(&format!("\x1b[{}B", r - row)),
            _ => {}
        }
        self.out.push('\r');
        if c > 0 {
            self.out.push_str(&format!("\x1b[{c}C"));
        }
        if cursor.is_some() {
            self.out.push_str("\x1b[?25h");
        }
        self.out.push_str(END);
        (self.at, self.shown) = ((r, c), live);
        self.flush()
    }

    fn flush(&mut self) -> io::Result<()> {
        self.written += self.out.len() as u64;
        let mut o = io::stdout().lock();
        o.write_all(self.out.as_bytes())?;
        o.flush()
    }

    /// The window has another size, or something else has written into it. The terminal has wrapped the old lines anew,
    /// each in its own way, so what is in the window is taken away and the last lines are printed again. Returns them.
    pub fn resized(&mut self) -> io::Result<Vec<Line>> {
        self.measure();
        let rows = |l: &Line| l.width().max(1).div_ceil(self.width);
        let above = self.shown.iter().take(self.at.0).map(rows).sum::<usize>() + self.at.1 / self.width;
        let before: usize = self.recent.iter().map(rows).sum();
        self.out.clear();
        if before + above >= self.height {
            self.out.push_str("\x1b[H"); // all of the window is ours
        } else {
            self.up(before + above); // above that is what your shell had shown
        }
        self.out.push_str("\x1b[J");
        (self.shown, self.hung, self.at) = (vec![], None, (0, 0));
        self.flush()?;
        let n = self.height.saturating_sub(4).min(self.recent.len());
        let last = self.recent.split_off(self.recent.len() - n);
        Ok(last.into())
    }

    /// Something the terminal itself understands: its title, its taskbar button, the bell. Only for text of our own.
    pub fn signal(&mut self, sequence: &str) {
        let _ = io::stdout().lock().write_all(sequence.as_bytes());
        let _ = io::stdout().flush();
    }

    pub fn title(&mut self, text: &str) {
        let clean: String = text.chars().filter(|c| !c.is_control()).take(80).collect();
        self.signal(&format!("\x1b]0;{clean}\x07"));
    }

    /// Takes the live area away and gives the terminal back.
    pub fn close(&mut self) {
        if std::mem::take(&mut self.raw) {
            let _ = self.frame(&[], vec![], None, None);
            restore();
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.close();
    }
}

/// Puts everything back that was changed about the terminal.
pub fn restore() {
    #[cfg(not(windows))]
    let _ = execute!(io::stdout(), event::PopKeyboardEnhancementFlags);
    let _ = execute!(io::stdout(), event::DisableBracketedPaste, event::DisableFocusChange, cursor::Show);
    let _ = terminal::disable_raw_mode();
    print!("{END}\x1b[0m\x1b]9;4;0\x07");
    let _ = io::stdout().flush();
}
