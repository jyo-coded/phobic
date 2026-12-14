//! What the live area shows: the answer being written, the eye with its figures, and the prompt, a question or a list.

use std::time::{Duration, Instant};

use phobic_core::hub::{EngineState, RunState};
use phobic_core::policy::Permission;
use phobic_core::store::ItemBody;

use super::app::{App, Flow};
use super::eye::{self, Eye, Pose};
use super::mind::{Mood, Tone};
use super::style::{width_of, Ink, Line, Style};
use super::themes::Look;
use crate::{brand, report, view};

pub const INTRO: Duration = Duration::from_millis(1500);
pub const ZAP: Duration = Duration::from_millis(420);
const NOISE: &[char] = &['0', '1', '#', '%', '&', '/', '\\', '<', '>', '=', '+', '*', '$', '@', 'x', 'f', '7', 'a', '9', 'e', '3', 'b'];

/// A loose character: another one every time, without a random generator
fn noise(i: usize, t: u128) -> char {
    NOISE[(i.wrapping_mul(7919) ^ (t as usize).wrapping_mul(104_729) ^ (i << 5)) % NOISE.len()]
}

/// Reading an answer again: the words go as the eye passes, and come back
pub struct Reader {
    lines: Vec<Line>,
    /// Line, first letter, letters
    words: Vec<(usize, usize, usize)>,
    since: Instant,
    /// For one word
    step: Duration,
}
const AWAY: Duration = Duration::from_millis(1800);

impl Reader {
    pub fn new(text: &str, width: usize, look: &Look) -> Reader {
        let lines = view::answer(text, width, look);
        let mut words = vec![];
        for (n, l) in lines.iter().enumerate() {
            let cells: Vec<char> = l.text().chars().collect();
            let mut i = 0;
            while i < cells.len() {
                if cells[i].is_whitespace() {
                    i += 1;
                    continue;
                }
                let from = i;
                while i < cells.len() && !cells[i].is_whitespace() {
                    i += 1;
                }
                words.push((n, from, i - from));
            }
        }
        // as long as it takes to enjoy, but a long answer is not a film
        let step = Duration::from_millis((22_000 / words.len().max(1) as u64).clamp(28, 120));
        Reader { lines, words, since: Instant::now(), step }
    }
    fn word(&self) -> usize {
        (self.since.elapsed().as_millis() / self.step.as_millis().max(1)) as usize
    }
    pub fn over(&self) -> bool {
        self.since.elapsed() > self.step * self.words.len() as u32 + AWAY + Duration::from_millis(500)
    }
    /// The lines around the word it is at, and the column of that word. `light`: the colour of what the eye looks at
    fn draw(&self, most: usize, vanish: bool, light: Ink, look: &Look) -> (Vec<Line>, f32) {
        let (at, t) = (self.word(), self.since.elapsed());
        let (row, col, _) = self.words.get(at).or(self.words.last()).copied().unwrap_or_default();
        let from = row.saturating_sub(most * 2 / 3).min(self.lines.len().saturating_sub(most));
        let mut out = vec![];
        for n in from..(from + most).min(self.lines.len()) {
            let mut cells: Vec<(char, Style)> = self.lines[n].0.iter().flat_map(|(t, s)| t.chars().map(|c| (c, *s))).collect();
            for (i, (_, first, len)) in self.words.iter().enumerate().filter(|(_, w)| w.0 == n) {
                let read = self.step * i as u32;
                for k in *first..(*first + *len).min(cells.len()) {
                    if i == at {
                        cells[k].1 = Style::new(light).bold().reverse();
                    } else if i < at && vanish {
                        let gone = t.saturating_sub(read);
                        if gone < AWAY {
                            cells[k] = ('·', look.s(look.line));
                        } else if gone < AWAY + Duration::from_millis(220) {
                            cells[k] = (noise(k + n, t.as_millis() / 60), Style::new(light));
                        } else if gone < AWAY + Duration::from_millis(700) {
                            cells[k].1 = Style::new(light);
                        }
                    } else if i < at {
                        cells[k].1 = look.dim();
                    }
                }
            }
            let mut l = Line::new();
            for (c, s) in cells {
                l.push(c.to_string(), s);
            }
            out.push(l);
        }
        (out, col as f32)
    }
}

/// Where a picture of the eye goes in the lines that are about to be shown
pub struct Hang {
    pub row: usize,
    pub col: usize,
    pub pose: Pose,
    /// The large one of the beginning
    pub big: bool,
}

impl App {
    pub fn tone(&self) -> Ink {
        match self.mind.tone {
            Tone::Ok => self.look.ok,
            Tone::Need => self.look.need,
            Tone::Bad => self.look.bad,
            Tone::Flare => eye::colour(self.mind.stance).flare(self.look.light),
        }
    }
    /// The colour of what comes from the eye
    fn light(&self) -> Ink {
        eye::colour(self.mind.stance).light(self.look.light)
    }

    /// The name burns like the iris: bright at the top, dark at the bottom
    fn embers(&self, row: usize) -> Style {
        let c = if self.caps.depth <= super::style::Depth::Basic {
            self.look.ember
        } else if self.look.light {
            [Ink::Rgb(214, 110, 0), Ink::Rgb(188, 66, 8), Ink::Rgb(128, 34, 8)][row]
        } else {
            [Ink::Rgb(255, 190, 84), Ink::Rgb(250, 122, 36), Ink::Rgb(196, 66, 22)][row]
        };
        Style::new(c).bold()
    }

    /// What to know first, as much of it as fits into one line
    fn first_keys(&self, width: usize) -> Line {
        let mut l = Line::new();
        for (key, what) in [("/help", "commands"), ("@", "files"), ("shift+tab", "how free it is")] {
            let more = l.clone().add(if l.0.is_empty() { "" } else { "    " }, Style::default()).add(key, self.look.s(self.look.accent)).add(format!("  {what}"), self.look.dim());
            if more.width() > width {
                break;
            }
            l = more;
        }
        l
    }

    /// What stays at the top of the conversation.
    pub fn banner(&self) -> Vec<Line> {
        let look = &self.look;
        let mark = brand::wordmark(brand::NAME);
        let wide = width_of(&mark[0]);
        let right = [Line::of(brand::TITLE, look.strong()).add(format!("  {}", env!("CARGO_PKG_VERSION")), look.dim()), Line::of(brand::MOTTO, look.quiet()), self.first_keys(self.screen.room().saturating_sub(if self.screen.width < wide + 46 { 2 } else { wide + 4 }))];
        let mut out = vec![Line::new()];
        if self.screen.width < wide + 46 || !self.caps.unicode {
            out.push(Line::of(format!(" {} ", brand::NAME.to_uppercase()), look.s(look.accent).bold().reverse()).add("  ", Style::default()).join(right[0].clone()));
            out.push(Line::of("  ", Style::default()).join(right[2].clone()));
        } else {
            for (i, m) in mark.iter().enumerate() {
                out.push(Line::of(format!("  {m}  "), self.embers(i)).join(right[i].clone()));
            }
        }
        out.push(Line::new());
        out
    }

    /// The beginning: a large eye gathers out of loose characters and opens, and the name falls into place.
    fn opening(&mut self, since: Duration) -> Vec<Line> {
        let t = since.as_secs_f32() / INTRO.as_secs_f32();
        let ease = |a: f32, b: f32| { let x = ((t - a) / (b - a)).clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
        let cols = (self.screen.width * 11 / 20).clamp(34, 58).min((self.screen.height.saturating_sub(7)) * 36 / 10);
        // its letters are still restless
        let shake = since.as_millis() / 90;
        if self.big.as_ref().is_none_or(|(n, e)| *n != shake || e.cols != cols) {
            self.big = Some((shake, Eye::best(cols, true, &include_str!("eye.rs")[(shake % 7) as usize..], self.cell())));
        }
        let open = ease(0.28, 0.5) * 0.66;
        let blink = if (0.8..0.88).contains(&t) { 0.1 } else { 1.0 };
        let look_at = if t < 0.6 { -0.55 * ease(0.42, 0.52) } else { -0.55 + 0.55 * ease(0.6, 0.72) };
        let p = Pose { here: ease(0.0, 0.34), lid: open * blink, open, x: look_at, y: 0.05, pupil: 0.5 - 0.36 * ease(0.3, 0.62), fire: 0.6 + 0.7 * ease(0.3, 0.6), spin: t * 1.5, green: self.mind.pose.green, grey: self.mind.pose.grey, tint: self.mind.pose.tint };
        let mut out = vec![Line::new()];
        let (tone, big) = (self.tone(), &self.big.as_ref().expect("just made").1);
        if big.fine.is_some() {
            self.hang = Some(Hang { row: 1, col: 2, pose: p, big: true });
            out.extend((0..big.rows).map(|_| Line::of(" ".repeat(cols + 2), Style::default())));
        } else {
            out.extend(big.draw(&p, tone, &self.look, self.caps.depth).into_iter().map(|l| Line::of("  ", Style::default()).join(l)));
        }
        let settled = ease(0.35, 0.95);
        for l in self.banner() {
            let n = l.width().max(1);
            let mut line = Line::new();
            let mut i = 0;
            for (text, s) in &l.0 {
                for c in text.chars() {
                    let edge = i as f32 / n as f32;
                    if edge < settled {
                        line.push(c.to_string(), *s);
                    } else if c != ' ' && edge < settled + 0.22 {
                        line.push(noise(i, since.as_millis() / 45).to_string(), Style::new(self.look.ember));
                    } else {
                        line.push(" ", Style::default());
                    }
                    i += 1;
                }
            }
            out.push(line);
        }
        out
    }

    /// The size of a character in points, if the eye is to be a picture here
    pub fn cell(&self) -> Option<(u16, u16)> {
        self.pictures.filter(|_| self.settings.effects.picture)
    }

    pub fn live(&mut self) -> (Vec<Line>, Option<(usize, usize)>) {
        self.hang = None;
        if let Some(i) = self.intro {
            return (self.opening(i.elapsed()), None);
        }
        let (w, height) = (self.width(), self.screen.height - 1);
        // from below: first what you need to act, then the eye, then what there is room for
        let eye_on = self.settings.effects.eye;
        let eye_rows = self.eye.rows;
        let big = eye_on && height >= eye_rows + 11 && w >= self.eye.cols + 34;
        let roomy = height >= eye_rows + 24;
        let most = height.saturating_sub(if big && roomy { eye_rows + 3 } else { 2 });
        let (low, mut cursor, list) = self.lower(w, most);
        let big = big && (!list || roomy);
        let mut mid = vec![];
        if big {
            mid = self.stage(w);
        }
        let room = height.saturating_sub(low.len() + mid.len());
        let mut top = self.upper(w, room);
        if top.is_empty() && low.len() + mid.len() < height {
            top.push(Line::new()); // some air between what was said and what is
        }
        if big && self.eye.fine.is_some() {
            self.hang = Some(Hang { row: top.len(), col: 1, pose: self.mind.pose, big: false });
        }
        top.extend(mid);
        if let Some((r, _)) = &mut cursor {
            *r += top.len();
        }
        top.extend(low);
        if let Some(z) = self.zap {
            self.sweep(&mut top, z.elapsed());
            if let Some(h) = &self.hang {
                // not through the picture: letters would cut holes into it
                let wide = h.col + self.eye.cols;
                for l in top.iter_mut().skip(h.row).take(self.eye.rows) {
                    *l = Line::of(" ".repeat(wide), Style::default()).join(l.skip(wide));
                }
            }
        }
        (top, cursor)
    }

    /// A band of loose characters passes from left to right.
    fn sweep(&self, lines: &mut [Line], since: Duration) {
        let at = since.as_secs_f32() / ZAP.as_secs_f32() * (self.width() as f32 + 24.0);
        for (n, l) in lines.iter_mut().enumerate() {
            let lead = at - n as f32 * 0.8;
            let mut line = Line::new();
            let (mut i, w) = (0usize, self.width());
            let old = std::mem::take(l).fill(w, Style::default());
            for (text, s) in old.0 {
                for c in text.chars() {
                    let d = lead - i as f32;
                    if (0.0..16.0).contains(&d) && noise(i, since.as_millis() / 30 + n as u128) < '8' {
                        line.push(noise(i + n * 31, since.as_millis() / 30).to_string(), Style::new(if d < 4.0 { self.look.accent } else { self.look.faint }));
                    } else {
                        line.push(c.to_string(), s);
                    }
                    i += 1;
                }
            }
            *l = line;
        }
    }

    /// What is being written or run right now.
    fn upper(&mut self, w: usize, room: usize) -> Vec<Line> {
        let look = self.look;
        let mut out: Vec<Line> = vec![];
        if let Some(r) = &self.reader {
            if r.over() {
                self.reader = None;
                self.mind.along = false;
            } else if room > 4 {
                let (lines, col) = r.draw(room.min(18) - 2, self.settings.effects.replay, self.light(), &look);
                self.pen = col;
                out.push(Line::new());
                out.extend(lines);
                out.push(Line::new());
                return out;
            }
        }
        if let Some(s) = &mut self.stream {
            let settle = Duration::from_millis(140);
            while s.fresh.front().is_some_and(|(t, _)| t.elapsed() > settle) {
                s.fresh.pop_front();
            }
            let mut lines = s.md.partial(&s.tail, w, &look);
            if self.settings.effects.reveal && !self.mind.still {
                // the newest letters settle out of loose ones
                let mut loose: usize = s.fresh.iter().map(|f| f.1).sum::<usize>().min(24);
                let t = self.start.elapsed().as_millis() / 55;
                for l in lines.iter_mut().rev() {
                    let mut cells: Vec<(char, Style)> = l.0.iter().flat_map(|(t, s)| t.chars().map(|c| (c, *s))).collect();
                    for (i, c) in cells.iter_mut().enumerate().rev() {
                        if loose == 0 {
                            break;
                        }
                        loose -= 1;
                        if c.0 != ' ' {
                            *c = (noise(i, t), Style::new(look.ember));
                        }
                    }
                    let mut line = Line::new();
                    for (c, s) in cells {
                        line.push(c.to_string(), s);
                    }
                    *l = line;
                    if loose == 0 {
                        break;
                    }
                }
            }
            self.pen = lines.last().map(Line::width).unwrap_or(0) as f32;
            out.extend(lines);
        }
        if let Some(t) = &self.tool {
            let mut lines = view::step(&t.body, w, &look);
            if matches!(&t.body, ItemBody::Tool { name, .. } if name == "run_command") || matches!(t.body, ItemBody::Check { .. }) {
                let n = room.saturating_sub(lines.len() + 1).min(8);
                if n > 0 {
                    lines.extend(view::tail(&self.output, n, w, &look));
                }
            }
            out.extend(lines);
        }
        if let Some((name, target, lines)) = self.draft.as_ref().filter(|_| self.busy()) {
            let l = Line::of(format!("{} ", view::verb(name).0), look.s(look.accent).bold()).add("drafting ", look.dim()).add(view::flat(target, 120), look.text());
            out.push(l.add(if *lines > 0 { format!("  {}", view::many(*lines as usize, "line")) } else { String::new() }, look.dim()).cut(w));
        }
        for q in &self.queued {
            out.push(Line::of("next ", look.dim()).add(view::flat(q, 200), look.quiet()).cut(w));
        }
        if let Some(j) = &self.job {
            let t = j.began.elapsed().as_secs();
            let time = format!("{}:{:02}", t / 60, t % 60);
            let part = if j.total > 0 { (j.done as f64 / j.total as f64).min(1.0) } else { 0.0 };
            let n = (w / 3).clamp(10, 36);
            let full = (part * n as f64) as usize;
            let count = match (j.bytes, j.total) {
                (_, 0) => String::new(),
                (true, _) => j.from.map(|(had, at)| pace(j.done, j.total, had, at.elapsed().as_secs_f64())).unwrap_or_default(),
                _ if j.step.1 > 1 => format!("  step {} of {}", j.step.0, j.step.1),
                _ => String::new(),
            };
            out.push(Line::of(format!("{} ", j.title), look.strong()).add(j.stage.clone(), look.quiet()).add(format!("  {time}"), look.dim()).cut(w));
            let mut bar = Line::of("█".repeat(full), look.s(look.ember)).add("░".repeat(n - full), look.s(look.line));
            if j.total > 0 {
                bar = bar.add(format!(" {:>3.0}%", part * 100.0), look.text());
            }
            out.push(bar.add(count, look.dim()).cut(w));
            if !j.note.is_empty() {
                out.push(Line::of(j.note.clone(), look.dim()).cut(w));
            }
            out.push(Line::of("Esc twice cancels it. You can go on reading meanwhile.", look.dim()).cut(w));
        }
        let cut = out.len().saturating_sub(room);
        out.drain(..cut);
        if !out.is_empty() && out.len() < room {
            out.push(Line::new());
        }
        out
    }

    /// The eye, and beside it what is going on in words and figures. Every number is the core's, or counted from what it sent.
    fn stage(&self, w: usize) -> Vec<Line> {
        let look = self.look;
        let pic = if self.eye.fine.is_some() { vec![Line::of(" ".repeat(self.eye.cols), Style::default()); self.eye.rows] } else { self.eye.draw(&self.mind.pose, self.tone(), &look, self.caps.depth) };
        let room = w.saturating_sub(self.eye.cols + 4);
        let mut side: Vec<Line> = vec![];
        let (_, words) = self.mind.mood.words();
        if !words.is_empty() && (self.busy() || self.job.is_some() || self.mind.mood == Mood::Along || !matches!(self.mind.mood, Mood::Idle | Mood::Typing)) {
            let tone = if self.mind.pose.tint > 0.5 { look.s(self.tone()).bold() } else { look.strong() };
            side.push(Line::of(words, tone).add(format!("  {}", self.detail()), look.quiet()));
            if self.busy() {
                let t = self.began.elapsed().as_secs();
                side.push(Line::of(if t > 59 { format!("{}:{:02} min", t / 60, t % 60) } else { format!("{t} s") }, look.dim()).add(if self.asks.is_empty() { "  Esc stops it" } else { "" }, look.dim()));
            }
        } else {
            side.push(Line::of(if self.model.is_empty() { if self.held.is_some() { "no model yet".into() } else { "…".to_string() } } else { self.model.clone() }, look.strong()).add(format!("  {}", report::engine_words(&self.engine)), look.dim()));
            let mut place = Line::of(view::path(&self.dir.display().to_string()), look.quiet());
            if let Some(b) = self.session.as_ref().and_then(|s| s.branch.clone()) {
                place = place.add(format!("  {b}"), look.s(look.accent));
            }
            side.push(place);
            if let Some(h) = self.held {
                side.push(if h { Line::of("guard on", look.s(look.ok)).add("  commands are held by the system", look.dim()) } else { Line::of("guard on", look.s(look.ok)).add("  commands are checked, not held: /sandbox", look.s(look.need)) });
            }
        }
        if self.settings.effects.gauge && side.len() + 3 <= self.eye.rows {
            let p = &self.mind.pose;
            side.push(Line::of("pupil ", look.dim()).add(format!("{:+.4} {:+.4}", p.x, p.y), look.quiet()));
            if !self.flow.quiet() || (self.busy() && !self.flow.last.is_empty()) {
                side.push(Line::of("in    ", look.dim()).add(self.flow.last.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "), look.quiet()));
                let most = self.flow.slots.iter().copied().max().unwrap_or(1).max(24) as f32;
                let bars: String = (0..Flow::N).map(|i| self.flow.slots.get(i).map(|s| if *s == 0 { '▁' } else { ['▂', '▃', '▄', '▅', '▆', '▇', '█'][((*s as f32 / most) * 6.0) as usize] }).unwrap_or('▁')).collect();
                side.push(Line::of("flow  ", look.dim()).add(bars, look.s(look.ember)));
            }
        }
        let first = (pic.len().saturating_sub(side.len())).div_ceil(2).min(pic.len());
        pic.into_iter().enumerate().map(|(i, l)| { let s = i.checked_sub(first).and_then(|i| side.get(i).cloned()).unwrap_or_default(); Line::of(" ", Style::default()).join(l).add("  ", Style::default()).join(s.cut(room)) }).collect()
    }

    fn detail(&self) -> String {
        let target = |n: usize| match self.tool.as_ref().map(|t| &t.body) { Some(ItemBody::Tool { target, .. }) => view::flat(target, n), Some(ItemBody::Check { command, .. }) => view::flat(command, n), _ => String::new() };
        match self.mind.mood {
            Mood::Writing => view::many(self.words, "word"),
            Mood::Loading => self.model.clone(),
            Mood::Drafting => self.draft.as_ref().map(|(_, t, n)| format!("{}  {}", view::flat(t, 40), view::many(*n as usize, "line"))).unwrap_or_default(),
            Mood::Reading | Mood::Editing | Mood::Running | Mood::Reaching | Mood::Checking => target(48),
            Mood::Ask => self.asks.front().map(|a| view::flat(&a.request.target, 48)).unwrap_or_default(),
            Mood::Done if self.speed > 0.0 => format!("{:.0} tokens/s", self.speed),
            Mood::Operating | Mood::Fetching | Mood::Probing => self.job.as_ref().map(|j| j.stage.clone()).unwrap_or_default(),
            Mood::Thinking => self.thinking.map(|(_, n)| view::many(n, "word")).unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// The part you act in. Returns the lines, the cursor, and whether it is a list that wants the room.
    fn lower(&mut self, w: usize, most: usize) -> (Vec<Line>, Option<(usize, usize)>, bool) {
        let look = self.look;
        if !self.asks.is_empty() {
            let (l, c) = self.question(w, most);
            return (l, c, false);
        }
        if let Some(f) = &self.form {
            let (l, c) = f.draw(w, &look);
            return (l, c, false);
        }
        if let Some(m) = &self.menu {
            let (l, c) = m.draw(w, most.min(m.rows.len() + m.about.len() * 2 + 4).min(30), &look);
            let list = l.len() > 10;
            return (l, c, list);
        }
        // the prompt
        // a model without refusals is marked like refusals switched off: nothing holds it back but the guard
        let edge = look.s(if self.off().is_some() || self.altered.is_some() { look.ember } else { look.line });
        let (name, colour) = match self.permission { Permission::Auto => ("", look.faint), Permission::Ask => ("ask first", look.need), Permission::Plan => ("plan only", look.accent) };
        let mut tags = Line::new();
        match (self.off(), &self.altered) {
            (Some(s), _) => tags = tags.add(format!(" refusals off {s} "), look.s(look.ember).bold()),
            (_, Some(a)) => tags = tags.add(format!(" {} ", a.label.to_lowercase()), look.s(look.ember).bold()),
            _ => {}
        }
        if !name.is_empty() {
            tags = tags.add(format!(" {name} "), look.s(colour).bold());
        }
        let rest = w.saturating_sub(2);
        let top = Line::of("╭", edge).add("─".repeat(rest.saturating_sub(tags.width() + 2)), edge).join(tags).add("──╮", edge).cut(w);
        let (text, (row, col)) = self.input.lines(w - 6);
        // a long text shows the part around the cursor
        let tall = (most / 2).clamp(3, 14);
        let from = if text.len() <= tall { 0 } else { row.saturating_sub(tall - 1).min(text.len() - tall) };
        let mut out = vec![top];
        for (i, l) in text.iter().enumerate().skip(from).take(tall) {
            let mark = Line::of("│ ", edge).add(if i == 0 { "› " } else { "  " }, look.s(look.accent).bold());
            let body = if self.input.is_empty() {
                let hint = match (self.state, self.held, self.ready) {
                    (RunState::Waiting, ..) => "a question is waiting",
                    (s, ..) if s != RunState::Idle => "add something for the next step",
                    (_, Some(_), false) => "no model yet: /models",
                    _ if self.session.is_some() => "reply",
                    _ => "what should it do?   / commands   @ files",
                };
                Line::of(hint, look.dim())
            } else if i == 0 && l.starts_with('/') {
                let (c, rest) = l.split_at(l.find(' ').unwrap_or(l.len()));
                Line::of(c, look.s(look.accent)).add(rest, look.text())
            } else {
                Line::of(l.clone(), look.text())
            };
            out.push(mark.join(body.fill(w - 6, Style::default())).add(" │", edge));
        }
        let cursor = (1 + row - from, 4 + col);
        self.caret = cursor.1 as f32;
        out.push(Line::of(format!("╰{}╯", "─".repeat(rest)), edge));
        if !self.hints.is_empty() {
            let most = most.saturating_sub(out.len()).clamp(3, 9);
            let from = self.hint.saturating_sub(most - 1);
            let wide = self.hints.iter().skip(from).take(most).map(|h| width_of(&h.name)).max().unwrap_or(0).min(w / 2);
            for (i, h) in self.hints.iter().enumerate().skip(from).take(most) {
                let on = i == self.hint;
                out.push(Line::of(if on { "  › " } else { "    " }, look.s(look.accent).bold()).join(Line::of(h.name.clone(), if on { look.strong() } else { look.quiet() }).fill(wide, Style::default())).add(format!("  {}", h.about), look.dim()).cut(w));
            }
        } else if let Some((t, _)) = &self.toast {
            out.push(Line::of("  ", Style::default()).join(t.clone()).cut(w));
        } else {
            out.push(self.footer(w));
        }
        (out, Some(cursor), false)
    }

    /// The last line: the mode, how free it is, the last step as you would type it, and how full the context is.
    fn footer(&self, w: usize) -> Line {
        let look = self.look;
        let mut l = Line::of(" ", Style::default());
        if self.settings.effects.eye && (self.screen.height < self.eye.rows + 12 || w < self.eye.cols + 34) {
            l = l.join(eye::small(&self.mind.pose, self.tone(), self.light(), &look)).add(" ", Style::default());
        }
        if self.settings.effects.line {
            let (mode, words) = self.mind.mood.words();
            let c = match mode { "HOLD" => look.need, "NORMAL" => look.faint, "INSERT" => look.accent, _ => look.ember };
            l = l.add(format!(" {mode} "), look.s(c).bold().reverse()).add(" ", Style::default());
            if self.screen.height < self.eye.rows + 12 && !words.is_empty() {
                l = l.add(format!("{words} "), look.quiet());
            }
        }
        l = l.add(match self.permission { Permission::Auto => "works freely", Permission::Ask => "asks first", Permission::Plan => "plans only" }, look.dim());
        l = l.add(match (self.off(), &self.altered) { (Some(_), _) => " · refusals off".into(), (_, Some(a)) => format!(" · {}", a.label.to_lowercase()), _ => String::new() }, look.s(look.ember));
        if self.settings.effects.line && !self.echo.is_empty() && w > 70 {
            l = l.add(format!("   {}", self.echo), look.dim());
        }
        let mut r = Line::new();
        if matches!(self.engine, EngineState::Loading { .. }) {
            r = r.add("loading  ", look.s(look.accent));
        }
        if self.speed > 0.0 {
            r = r.add(format!("{:.0}/s  ", self.speed), look.dim());
        }
        if let Some(m) = self.session.as_ref().map(|s| &s.meta).filter(|m| m.context_limit > 0 && m.context_used > 0) {
            let part = (m.context_used as f32 / m.context_limit as f32).min(1.0);
            let n = (part * 8.0).round() as usize;
            let c = if part > 0.85 { look.need } else { look.soft };
            r = r.add("▰".repeat(n), look.s(c)).add("▱".repeat(8 - n), look.s(look.line)).add(format!(" {:.0}%", part * 100.0), look.dim());
        }
        l.apart(r, w, Style::default())
    }

    /// A question of the guard. It takes the place of the prompt, and nothing is drawn over it.
    fn question(&self, w: usize, most: usize) -> (Vec<Line>, Option<(usize, usize)>) {
        let look = self.look;
        let Some(q) = self.asks.front() else { return (vec![], None) };
        let r = &q.request;
        let need = look.s(look.need).bold();
        let bar = || Line::of("▌ ", need);
        let more = if self.asks.len() > 1 { format!("  ({} more)", self.asks.len() - 1) } else { String::new() };
        let mut out = vec![Line::new(), bar().add(view::question(r), need).add(more, look.dim()).cut(w)];
        let list = App::answers(r);
        let room = most.saturating_sub(list.len() + 7).max(2);
        let mut body: Vec<Line> = vec![];
        if r.diff.is_none() {
            body.extend(r.target.lines().flat_map(|l| Line::of(l, look.text()).wrap(w - 4, 2)));
        } else if let Some(d) = &r.diff {
            body.extend(view::diff(d, 400, w - 2, &look));
        }
        let hidden = body.len().saturating_sub(room);
        out.extend(body.into_iter().take(room).map(|l| bar().join(l)));
        if hidden > 0 {
            out.push(bar().add(format!("{hidden} more lines are not shown here. Ctrl+O prints all of it."), need));
        }
        out.extend(Line::of(r.reason.clone(), look.quiet()).wrap(w - 4, 0).into_iter().map(|l| bar().join(l)));
        out.push(bar());
        if let Some(note) = &q.note {
            let (lines, (row, col)) = note.lines(w - 8);
            let at = (out.len() + 1 + row, 4 + col);
            out.push(bar().add("No. What should it do instead?", look.strong()).add("  (may stay empty)", look.dim()));
            for (i, l) in lines.iter().enumerate() {
                out.push(bar().add(if i == 0 { "› " } else { "  " }, look.s(look.accent).bold()).add(l.clone(), look.text()));
            }
            out.push(bar().add("Enter sends no · Esc back", look.dim()));
            return (out, Some(at));
        }
        for (i, (key, words, _)) in list.iter().enumerate() {
            let on = i == q.at;
            out.push(bar().add(if on { "› " } else { "  " }, look.s(look.accent).bold()).add(format!("{words:<40}"), if on { look.strong() } else { look.quiet() }).add(key.to_string(), look.dim()).cut(w));
        }
        out.push(bar().add("Enter choose · Esc no · Ctrl+C stop PHOBIC", look.dim()).cut(w));
        (out, None)
    }
}

/// "422 of 533 MB, 1.1 MB/s, 2 min left". `had` bytes were there before this began, `s` seconds ago.
fn pace(done: u64, total: u64, had: u64, s: f64) -> String {
    let mb = |n: u64| n as f64 / 1e6;
    let amount = if total > 1 { format!("  {:.0} of {:.0} MB", mb(done), mb(total)) } else { format!("  {:.0} MB", mb(done)) };
    let rate = mb(done.saturating_sub(had)) / s.max(0.1);
    if s < 1.0 || rate < 0.05 {
        return amount;
    }
    let left = mb(total.saturating_sub(done)) / rate;
    amount + &format!(", {rate:.1} MB/s") + &if total <= 1 { String::new() } else if left < 60.0 { ", less than a minute left".into() } else { format!(", {:.0} min left", (left / 60.0).ceil()) }
}

#[cfg(test)]
mod tests {
    use super::pace;

    #[test]
    fn a_download_that_goes_on_is_not_faster_than_it_is() {
        assert_eq!(pace(422_000_000, 533_000_000, 417_000_000, 5.0), "  422 of 533 MB, 1.0 MB/s, 2 min left");
        assert_eq!(pace(422_000_000, 533_000_000, 417_000_000, 0.4), "  422 of 533 MB", "too early to tell");
        assert_eq!(pace(500_000_000, 533_000_000, 0, 50.0), "  500 of 533 MB, 10.0 MB/s, less than a minute left");
        assert_eq!(pace(5_000_000, 1, 0, 5.0), "  5 MB, 1.0 MB/s", "some servers don't say how much it will be");
        assert_eq!(pace(5_000_000, 9_000_000, 5_000_000, 30.0), "  5 of 9 MB", "it stands still");
    }
}
