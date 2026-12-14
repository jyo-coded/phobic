//! The eye's mind, as in the desktop app: real events decide a mood, the mood decides the pose.
//!
//! The rule that matters most: a working mood needs a working agent. The eye never looks busy on its own.

use std::collections::HashSet;

use phobic_core::hub::{EngineState, RunState, UiEvent};
use phobic_core::policy::Verdict;
use phobic_core::refusals::Stance;
use phobic_core::store::{ItemBody, Level, Offer, ToolState};

use super::eye::{colour, Colour, Iris, Pose};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Gaze {
    You,
    Away,
    Down,
    Side,
    /// Your words, as they are read
    Words,
    /// The newest word of the answer
    Tail,
    /// The step that runs
    Step,
    /// The question of the guard
    Ask,
    /// Where you type
    Caret,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    Ok,
    Need,
    Bad,
    /// The bright form of the colour the eye has anyway
    Flare,
}

#[rustfmt::skip]
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mood {
    // at rest
    Idle, Typing, Drowsy, Asleep,
    // the agent works
    Scan, Along, Queued, Loading, Thinking, Writing, Drafting, Reading, Editing, Running, Reaching, Checking,
    // longer work outside of a conversation
    Operating, Fetching, Probing,
    // it needs you
    Ask,
    // something happened
    Greet, Passed, Failed, Flinch, Refused, Link, Declined, Done, Stopped, Undone, Unlocked, Locked, Ready,
}

struct Plan {
    gaze: Gaze,
    lid: f32,
    pupil: f32,
    fire: f32,
    tone: Option<Tone>,
    /// Restless movements: how far, and how long between them in ms
    stir: Option<(f32, f32)>,
    turn: f32,
    /// Passes after this many ms
    hold: f64,
}

impl Mood {
    fn plan(self) -> Plan {
        use Gaze::*;
        let p = |gaze, lid, pupil, fire| Plan { gaze, lid, pupil, fire, tone: None, stir: None, turn: 0.0, hold: 1000.0 };
        match self {
            Mood::Idle => p(You, 0.54, 0.3, 1.0),
            Mood::Typing => p(Caret, 0.62, 0.42, 1.1),
            Mood::Drowsy => p(Down, 0.2, 0.2, 0.65),
            Mood::Asleep => p(Down, 0.0, 0.2, 0.5),
            Mood::Scan => p(Words, 0.66, 0.14, 1.2),
            Mood::Along => p(Words, 0.6, 0.16, 1.2),
            Mood::Queued => p(Side, 0.4, 0.3, 0.85),
            Mood::Loading => Plan { turn: 0.5, ..p(Down, 0.36, 0.14, 0.8) },
            Mood::Thinking => Plan { stir: Some((0.3, 1100.0)), turn: 0.45, ..p(Away, 0.5, 0.18, 1.1) },
            Mood::Writing => Plan { turn: 0.12, ..p(Tail, 0.58, 0.28, 1.2) },
            Mood::Drafting => Plan { turn: 0.25, ..p(Step, 0.54, 0.24, 1.2) },
            Mood::Reading => Plan { stir: Some((0.5, 170.0)), ..p(Step, 0.56, 0.14, 1.15) },
            Mood::Editing => p(Step, 0.46, 0.2, 1.45),
            Mood::Running => Plan { turn: 0.6, ..p(Step, 0.58, 0.3, 1.25) },
            Mood::Reaching => Plan { turn: 0.9, ..p(Step, 0.74, 0.75, 1.2) },
            Mood::Checking => Plan { stir: Some((0.2, 420.0)), turn: 0.3, ..p(Step, 0.46, 0.12, 1.15) },
            Mood::Operating => Plan { tone: Some(Tone::Flare), turn: 1.3, ..p(Step, 0.52, 0.14, 1.4) },
            Mood::Fetching => Plan { turn: 0.5, ..p(Step, 0.56, 0.3, 1.0) },
            Mood::Probing => Plan { stir: Some((0.7, 300.0)), ..p(Step, 0.7, 0.14, 1.2) },
            Mood::Ask => Plan { tone: Some(Tone::Need), ..p(Gaze::Ask, 0.88, 0.7, 1.2) },
            Mood::Greet => Plan { hold: 1100.0, ..p(You, 0.66, 0.45, 1.0) },
            Mood::Passed => Plan { tone: Some(Tone::Ok), hold: 1300.0, ..p(Step, 0.54, 0.45, 1.0) },
            Mood::Failed => Plan { tone: Some(Tone::Bad), hold: 1500.0, ..p(Step, 0.36, 0.08, 1.0) },
            Mood::Flinch => Plan { tone: Some(Tone::Bad), hold: 240.0, ..p(Step, 0.05, 0.05, 1.0) },
            Mood::Refused => Plan { tone: Some(Tone::Bad), hold: 1900.0, ..p(Step, 0.52, 0.08, 1.2) },
            Mood::Link => Plan { tone: Some(Tone::Ok), hold: 700.0, ..p(Side, 0.74, 0.75, 1.0) },
            Mood::Declined => Plan { hold: 2000.0, ..p(Down, 0.34, 0.3, 0.7) },
            Mood::Done => Plan { hold: 1500.0, ..p(Tail, 0.6, 0.45, 1.0) },
            Mood::Stopped => p(Caret, 0.4, 0.3, 1.0),
            Mood::Undone => Plan { turn: -7.0, hold: 900.0, ..p(You, 0.56, 0.4, 1.0) },
            Mood::Unlocked => Plan { tone: Some(Tone::Flare), turn: 5.0, hold: 1500.0, ..p(You, 0.92, 0.05, 1.8) },
            Mood::Locked => Plan { turn: -5.0, ..p(You, 0.52, 0.3, 1.0) },
            Mood::Ready => Plan { tone: Some(Tone::Ok), hold: 1800.0, ..p(You, 0.74, 0.6, 1.0) },
        }
    }
    /// The name in the status line, after the modes of an editor, and the words beside the eye.
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Mood::Scan => ("READ", "your request"),
            Mood::Along => ("READ", "reading it again"),
            Mood::Queued => ("WAIT", "waiting for the model"),
            Mood::Loading => ("LOAD", "loading"),
            Mood::Thinking => ("THINK", "thinking"),
            Mood::Writing => ("WRITE", "writing"),
            Mood::Drafting => ("WRITE", "drafting"),
            Mood::Reading => ("READ", "reading"),
            Mood::Editing => ("WRITE", "writing"),
            Mood::Running => ("RUN", "running"),
            Mood::Reaching => ("NET", "opening"),
            Mood::Checking => ("TEST", "checking"),
            Mood::Operating => ("ABL", "working on the model"),
            Mood::Fetching => ("GET", "downloading"),
            Mood::Probing => ("TEST", "trying to break out"),
            Mood::Ask => ("HOLD", "waits for you"),
            Mood::Passed => ("NORMAL", "it passes"),
            Mood::Failed => ("NORMAL", "that failed"),
            Mood::Flinch | Mood::Refused => ("NORMAL", "refused"),
            Mood::Link => ("NORMAL", "connected"),
            Mood::Declined => ("NORMAL", "the model declined"),
            Mood::Done => ("NORMAL", "done"),
            Mood::Stopped => ("NORMAL", "stopped"),
            Mood::Undone => ("NORMAL", "went back"),
            Mood::Unlocked => ("NORMAL", "refusals off"),
            Mood::Locked => ("NORMAL", "refusals on"),
            Mood::Ready => ("NORMAL", "ready"),
            Mood::Typing => ("INSERT", ""),
            Mood::Idle | Mood::Drowsy | Mood::Asleep | Mood::Greet => ("NORMAL", ""),
        }
    }
}

const TIRED: f64 = 75_000.0;
const ASLEEP: f64 = 83_000.0;
/// You stopped typing this long ago: it looks at you instead of your words
const STARE: f64 = 3_000.0;
const LONG_AGO: f64 = -1e9;

pub struct Mind {
    pub pose: Pose,
    pub mood: Mood,
    pub tone: Tone,
    /// Poses only, no movement
    pub still: bool,
    /// Blinks and dozes off
    pub lively: bool,
    /// Reads your request when it arrives
    pub scans: bool,
    /// Longer work outside of a conversation, and how much of it is done
    pub job: Option<(Mood, f32)>,
    /// It reads an answer again
    pub along: bool,
    run: RunState,
    step: Mood,
    asked: HashSet<i64>,
    /// What the refusal switch really is at. Nothing else gives the eye its colour
    pub stance: Stance,
    flash: Option<(Mood, f64)>,
    active: f64,
    typed: f64,
    blink: f64,
    next_blink: f64,
    scan_until: f64,
    stir_at: f64,
    shift: (f32, f32),
    seed: u32,
}

impl Mind {
    pub fn new(seed: u32) -> Mind {
        Mind {
            pose: Pose::default(),
            mood: Mood::Asleep,
            tone: Tone::Flare,
            still: false,
            lively: true,
            scans: true,
            job: None,
            along: false,
            run: RunState::Idle,
            step: Mood::Thinking,
            asked: HashSet::new(),
            stance: Stance::Unknown,
            flash: None,
            active: 0.0,
            typed: LONG_AGO,
            blink: LONG_AGO,
            next_blink: 0.0,
            scan_until: 0.0,
            stir_at: 0.0,
            shift: (0.0, 0.0),
            seed: seed | 1,
        }
    }
    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed % 10_000) as f32 / 10_000.0
    }
    pub fn show(&mut self, mood: Mood, now: f64) {
        self.flash = Some((mood, now + mood.plan().hold));
        self.active = now;
    }
    /// You pressed a key.
    pub fn typed(&mut self, now: f64) {
        (self.typed, self.active) = (now, now);
    }
    /// Another session is on screen.
    pub fn view(&mut self, stance: Stance, now: f64) {
        (self.run, self.step, self.stance) = (RunState::Idle, Mood::Thinking, stance);
        self.asked.clear();
        self.show(Mood::Greet, now);
    }

    /// What the switch is at now. If it was switched, that shows; not if it only became known.
    pub fn turn(&mut self, stance: Stance, now: f64) {
        if stance != self.stance && stance != Stance::Unknown && self.stance != Stance::Unknown {
            self.show(if stance == Stance::On { Mood::Locked } else { Mood::Unlocked }, now);
        }
        self.stance = stance;
    }

    /// A real event of the session on screen.
    pub fn hear(&mut self, e: &UiEvent, now: f64) {
        match e {
            UiEvent::Engine { engine: EngineState::Failed { .. } } => self.show(Mood::Failed, now),
            UiEvent::Session { state, .. } => {
                if *state == RunState::Working && matches!(self.run, RunState::Idle | RunState::Loading | RunState::Queued) && self.step != Mood::Scan {
                    self.step = Mood::Thinking;
                }
                self.run = *state;
            }
            UiEvent::Item { item } => match &item.body {
                ItemBody::User { text, .. } => {
                    self.step = if self.scans && !self.still { Mood::Scan } else { Mood::Thinking };
                    self.scan_until = now + (text.len() as f64 * 6.0).clamp(350.0, 1500.0);
                }
                ItemBody::Assistant { .. } => self.step = Mood::Writing,
                ItemBody::Thinking { .. } => self.step = Mood::Thinking,
                ItemBody::Notice { level, offer, .. } => match (offer, level) {
                    (Some(Offer::RetryUnrestricted | Offer::RetryStronger), _) => self.show(Mood::Declined, now),
                    (_, Level::Error) => self.show(Mood::Failed, now),
                    _ => {}
                },
                ItemBody::End { stopped, .. } => self.show(if *stopped { Mood::Stopped } else { Mood::Done }, now),
                ItemBody::Tool { name, state, .. } => {
                    let mood = match name.as_str() {
                        "read_file" | "list_dir" | "search" => Mood::Reading,
                        "write_file" | "edit_file" => Mood::Editing,
                        "fetch_url" => Mood::Reaching,
                        _ => Mood::Running,
                    };
                    self.work(*state, mood, now)
                }
                ItemBody::Check { state, .. } => {
                    self.work(*state, Mood::Checking, now);
                    if *state == ToolState::Done {
                        self.show(Mood::Passed, now);
                    }
                }
            },
            UiEvent::Delta { .. } => self.step = Mood::Writing,
            UiEvent::Draft { .. } => self.step = Mood::Drafting,
            UiEvent::Guard { event } if event.layer == "network" && event.verdict != Verdict::Ask => self.show(if event.verdict == Verdict::Deny { Mood::Flinch } else { Mood::Link }, now),
            UiEvent::Approval { request } => {
                self.asked.insert(request.id);
                self.flash = None;
            }
            UiEvent::ApprovalClosed { id, .. } => drop(self.asked.remove(id)),
            UiEvent::SessionReset { .. } => self.show(Mood::Undone, now),
            _ => return,
        }
        self.active = now;
    }
    fn work(&mut self, state: ToolState, mood: Mood, now: f64) {
        match state {
            ToolState::Running => (self.step, self.flash) = (mood, None),
            ToolState::Waiting => {}
            other => {
                self.step = Mood::Thinking;
                match other {
                    ToolState::Blocked => self.show(Mood::Flinch, now),
                    ToolState::Failed => self.show(Mood::Failed, now),
                    _ => {}
                }
            }
        }
    }

    /// What is going on, without the short reactions.
    pub fn base(&self, now: f64) -> Mood {
        if !self.asked.is_empty() {
            return Mood::Ask;
        }
        let step = if self.step == Mood::Scan && now > self.scan_until { Mood::Thinking } else { self.step };
        match self.run {
            RunState::Queued if step != Mood::Scan => return Mood::Queued,
            RunState::Loading if step != Mood::Scan => return Mood::Loading,
            RunState::Idle => {}
            _ => return step,
        }
        if let Some((m, _)) = self.job {
            return m;
        }
        if self.along {
            return Mood::Along;
        }
        if now - self.typed < STARE {
            return Mood::Typing;
        }
        let rest = now - self.active;
        if rest < TIRED || !self.lively {
            Mood::Idle
        } else if rest < ASLEEP {
            Mood::Drowsy
        } else {
            Mood::Asleep
        }
    }

    /// Moves the pose on. Returns how many ms nothing will change; infinity until something happens.
    pub fn tick(&mut self, now: f64, dt: f64, aim: impl Fn(Gaze) -> Option<(f32, f32)>) -> f64 {
        if let Some((m, _)) = self.flash.filter(|(_, until)| now >= *until) {
            self.flash = None;
            if m == Mood::Flinch {
                self.show(Mood::Refused, now);
            }
        }
        let base = self.base(now);
        let mood = if matches!(base, Mood::Ask | Mood::Along) { base } else { self.flash.map(|f| f.0).unwrap_or(base) };
        let m = mood.plan();
        let life = self.lively && !self.still;
        let sleepy = matches!(self.mood, Mood::Asleep | Mood::Drowsy);
        if mood != self.mood {
            (self.mood, self.stir_at) = (mood, 0.0);
        }
        match m.stir {
            Some((far, every)) if !self.still => {
                if now >= self.stir_at {
                    self.shift = ((self.random() - 0.5) * 2.0 * far, (self.random() - 0.5) * far);
                    self.stir_at = now + every as f64 * (0.6 + self.random() as f64 * 0.8);
                }
            }
            _ => self.shift = (0.0, 0.0),
        }
        // where that is when nobody knows, or when nothing may move
        let roughly = match m.gaze {
            Gaze::You => (0.0, 0.0),
            Gaze::Away => (0.5, -0.75),
            Gaze::Down => (0.0, 0.6),
            Gaze::Side => (0.9, 0.1),
            Gaze::Words | Gaze::Tail | Gaze::Step => (0.8, -0.2),
            Gaze::Ask => (0.4, 0.9),
            Gaze::Caret => (0.3, 0.9),
        };
        let (x, y) = if self.still { None } else { aim(m.gaze) }.unwrap_or(roughly);
        if life && mood != Mood::Asleep && now >= self.next_blink {
            if self.next_blink > 0.0 {
                self.blink = now;
            }
            self.next_blink = now + if self.random() < 0.14 { 320.0 } else { 2800.0 + self.random() as f64 * 5600.0 };
        }
        let b = if life { ((now - self.blink) / 220.0) as f32 } else { 1.0 };
        let blinking = (0.0..1.0).contains(&b);
        let shut = if !blinking {
            0.0
        } else if b < 0.4 {
            b / 0.4
        } else {
            1.0 - (b - 0.4) / 0.6
        };
        let mut moving = blinking;
        let still = self.still;
        /* a step towards a value that covers two thirds of the way in `ms` */
        let mut go = |from: f32, to: f32, ms: f64| {
            if still || (to - from).abs() < 0.012 {
                return to;
            }
            moving = true;
            from + (to - from) * (1.0 - (-dt / ms).exp()) as f32
        };
        let p = &mut self.pose;
        p.here = go(p.here, 1.0, 130.0);
        let wide = if p.here > 0.6 { m.lid } else { 0.0 };
        let lids = match () {
            _ if wide < p.open && mood == Mood::Drowsy => 900.0,
            _ if wide < p.open => 70.0,
            _ if sleepy => 260.0,
            _ => 115.0,
        };
        p.open = go(p.open, wide, lids);
        p.lid = p.open * (1.0 - shut);
        let pace = if matches!(m.gaze, Gaze::Tail | Gaze::Words | Gaze::Caret) { 80.0 } else { 55.0 };
        p.x = go(p.x, x + self.shift.0, pace);
        p.y = go(p.y, y + self.shift.1, pace);
        let part = self.job.map(|j| j.1).unwrap_or(0.0);
        p.pupil = go(p.pupil, if mood == Mood::Fetching { 0.1 + 0.8 * part } else { m.pupil }, 170.0);
        let Colour { iris, heat, .. } = *colour(self.stance);
        p.green = go(p.green, (iris == Iris::Green) as u8 as f32, 260.0);
        p.grey = go(p.grey, (iris == Iris::Grey) as u8 as f32, 260.0);
        if m.tone.is_some() || heat > 0.0 {
            self.tone = m.tone.unwrap_or(Tone::Flare);
        }
        let tint = match () {
            _ if mood == Mood::Operating => 0.2 + 0.8 * part,
            _ if m.tone.is_some() => 1.0,
            _ => heat,
        };
        p.tint = go(p.tint, tint, 150.0);
        p.fire = go(p.fire, m.fire + if heat > 0.0 { 0.25 } else { 0.0 }, 190.0);
        if !still {
            p.spin += m.turn * dt as f32 / 1000.0;
        }
        if moving {
            return 0.0;
        }
        if mood == Mood::Asleep || still {
            return self.flash.map(|f| (f.1 - now).max(10.0)).unwrap_or(f64::INFINITY);
        }
        let mut next: f64 = if m.turn != 0.0 { 160.0 } else { 60_000.0 };
        let coming = [
            self.flash.map(|f| f.1).unwrap_or(0.0),
            if m.stir.is_some() { self.stir_at } else { 0.0 },
            if life { self.next_blink } else { 0.0 },
            self.typed + STARE,
            if self.step == Mood::Scan { self.scan_until } else { 0.0 },
            self.active + if mood == Mood::Drowsy { ASLEEP } else { TIRED },
        ];
        for at in coming.into_iter().filter(|at| *at > now) {
            next = next.min(at - now);
        }
        next.max(10.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(m: &mut Mind, now: &mut f64, ms: f64, aim: (f32, f32)) -> Vec<Mood> {
        let (mut seen, end) = (vec![], *now + ms);
        while *now < end {
            m.tick(*now, 20.0, |g| (g == Gaze::Caret).then_some(aim));
            if seen.last() != Some(&m.mood) {
                seen.push(m.mood);
            }
            *now += 20.0;
        }
        seen
    }

    #[test]
    fn never_busy_on_its_own_and_sleeps() {
        let (mut m, mut now) = (Mind::new(7), 0.0);
        m.view(Stance::On, now);
        assert_eq!(run(&mut m, &mut now, 90_000.0, (0.0, 0.0)), [Mood::Greet, Mood::Idle, Mood::Drowsy, Mood::Asleep]);
        assert_eq!(m.tick(now, 20.0, |_| None), f64::INFINITY, "asleep, nothing has to be drawn");
        m.typed(now);
        run(&mut m, &mut now, 900.0, (0.0, 0.0));
        assert!(m.mood == Mood::Typing && m.pose.open > 0.5);
    }

    #[test]
    fn looks_at_your_words_then_at_you() {
        let (mut m, mut now) = (Mind::new(3), 0.0);
        m.view(Stance::On, now);
        run(&mut m, &mut now, 2000.0, (-0.9, 0.8));
        m.typed(now);
        run(&mut m, &mut now, 800.0, (-0.9, 0.8));
        assert!(m.pose.x < -0.8);
        run(&mut m, &mut now, 4000.0, (-0.9, 0.8));
        assert!(m.mood == Mood::Idle && m.pose.x.abs() < 0.02, "three seconds later it looks at you");
    }

    #[test]
    fn still_means_still() {
        let (mut m, mut now) = (Mind::new(3), 0.0);
        (m.still, m.lively) = (true, false);
        m.view(Stance::On, now);
        run(&mut m, &mut now, 1500.0, (0.0, 0.0));
        let pose = m.pose;
        run(&mut m, &mut now, 30_000.0, (0.0, 0.0));
        assert_eq!(pose, m.pose);
    }

    #[test]
    fn the_colour_follows_the_switch_and_every_switching_shows_once() {
        let (mut m, mut now) = (Mind::new(3), 0.0);
        m.lively = false;
        let shown = |m: &Mind| [m.pose.green, m.pose.grey, m.pose.tint].map(|v| (v * 100.0).round() as i32);
        run(&mut m, &mut now, 2000.0, (0.0, 0.0));
        assert_eq!(shown(&m), [0, 100, 0], "nothing is known yet: grey");
        m.turn(Stance::On, now);
        assert!(!run(&mut m, &mut now, 2000.0, (0.0, 0.0)).contains(&Mood::Locked), "it only became known");
        assert_eq!(shown(&m), [100, 0, 0]);
        for (stance, colours, mood) in [(Stance::Off, [0, 0, 0], Mood::Unlocked), (Stance::Stronger, [0, 0, 85], Mood::Unlocked), (Stance::On, [100, 0, 0], Mood::Locked)] {
            m.turn(stance, now);
            m.turn(stance, now);
            assert_eq!(run(&mut m, &mut now, 4000.0, (0.0, 0.0)), [mood, Mood::Idle]);
            assert_eq!(shown(&m), colours, "{stance:?}");
        }
    }
}
