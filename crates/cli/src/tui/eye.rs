//! The eye of the desktop app, in the cells of a terminal: a heavy slanted lid, a slit for a pupil, an iris that burns,
//! made of the text it looks at. It knows nothing about the agent; `mind.rs` decides the pose.

use std::sync::LazyLock;

use phobic_core::refusals::Stance;
use serde_json::Value;

use super::fine::Fine;
use super::style::{Depth, Ink, Line, Style};
use super::themes::{mix, Look, Rgb};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// 0 closed, 0.6 at ease, 1 wide open
    pub lid: f32,
    /// The same without a blink that is just passing
    pub open: f32,
    /// Where it looks, -1 to 1. Right and down are positive
    pub x: f32,
    pub y: f32,
    /// 0 a thin slit, 1 wide
    pub pupil: f32,
    /// How far the iris is green or grey instead of amber: the state of the refusal switch
    pub green: f32,
    pub grey: f32,
    /// How far its colour has gone from there to the tone of the moment
    pub tint: f32,
    /// How brightly it burns: 1 as usual
    pub fire: f32,
    /// Turn of the fibres, in radians
    pub spin: f32,
    /// 0 gone, 1 here. In between it gathers from loose characters
    pub here: f32,
}

impl Default for Pose {
    fn default() -> Pose {
        Pose { lid: 0.0, open: 0.0, x: 0.0, y: 0.0, pupil: 0.3, green: 0.0, grey: 1.0, tint: 0.0, fire: 0.5, spin: 0.0, here: 0.0 }
    }
}

const IRIS: f32 = 0.43;
const REACH: f32 = 0.52;
const RISE: f32 = 0.2;
const BALL: f32 = 1.06;
/// A cell is about twice as tall as it is wide
const TALL: f32 = 2.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Iris {
    Amber,
    Green,
    Grey,
}
/// What belongs to a state of the refusal switch
pub struct Colour {
    pub iris: Iris,
    /// How far the iris goes to its flare while that state lasts
    pub heat: f32,
    flare: [Rgb; 2],
    light: [Rgb; 2],
}
/// All colours of the eye come from one file that the desktop app reads, too.
struct Colours {
    modes: [Colour; 4],
    irises: [[Vec<(f32, Rgb)>; 2]; 3],
}
static COLOURS: LazyLock<Colours> = LazyLock::new(|| {
    let v: Value = serde_json::from_str(include_str!("../../../../assets/eye.json")).expect("assets/eye.json");
    let rgb = |v: &Value| -> Rgb { std::array::from_fn(|i| v[i].as_u64().expect("a colour") as u8) };
    let both = |v: &Value| ["dark", "paper"].map(|g| rgb(&v[g]));
    let mode = |name: &str| {
        let m = &v["modes"][name];
        let iris = match m["iris"].as_str() { Some("amber") => Iris::Amber, Some("green") => Iris::Green, _ => Iris::Grey };
        Colour { iris, heat: m["heat"].as_f64().expect("heat") as f32, flare: both(&m["flare"]), light: both(&m["light"]) }
    };
    let stops = |v: &Value| v.as_array().expect("an iris").iter().map(|s| (s[0].as_f64().expect("a place") as f32, rgb(&s[1]))).collect();
    Colours { modes: ["on", "off", "stronger", "unknown"].map(mode), irises: ["amber", "green", "grey"].map(|i| ["dark", "paper"].map(|g| stops(&v["irises"][i][g]))) }
});
pub fn colour(s: Stance) -> &'static Colour {
    &COLOURS.modes[match s { Stance::On => 0, Stance::Off => 1, Stance::Stronger => 2, Stance::Unknown => 3 }]
}
impl Colour {
    pub fn flare(&self, light: bool) -> Ink {
        let [r, g, b] = self.flare[light as usize];
        Ink::Rgb(r, g, b)
    }
    /// For what comes from the eye: its small form, and the words it reads
    pub fn light(&self, light: bool) -> Ink {
        let [r, g, b] = self.light[light as usize];
        Ink::Rgb(r, g, b)
    }
}

pub(super) fn clamp(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}
pub(super) fn step(a: f32, b: f32, v: f32) -> f32 {
    let t = clamp((v - a) / (b - a));
    t * t * (3.0 - 2.0 * t)
}
/// Smooth random values around a circle: the fibres of the iris, the strokes of the brow
pub(super) fn fibres(n: usize, seed: f32, turns: f32) -> f32 {
    let v = |i: usize| (((i % n + 1) as f32 * 91.7 + seed).sin() * 43758.5).abs().fract();
    let t = turns.rem_euclid(1.0) * n as f32;
    let (i, f) = (t as usize, t.fract());
    v(i) + (v(i + 1) - v(i)) * f * f * (3.0 - 2.0 * f)
}
pub(super) fn grain(i: usize) -> f32 {
    ((i as f32 * 12.9898 + 4.1).sin() * 43758.547).abs().fract()
}
/// The iris at `at`, from the edge of the pupil to the rim, with the colours of the moment
pub(super) fn burn(p: &Pose, light: bool, at: f32) -> [f32; 3] {
    let parts = [1.0 - p.green - p.grey, p.green, p.grey];
    let mut out = [0.0; 3];
    for (stops, part) in COLOURS.irises.iter().zip(parts).filter(|(_, part)| *part > 0.0) {
        for (sum, c) in out.iter_mut().zip(stop(&stops[light as usize], at)) {
            *sum += c * part;
        }
    }
    out
}
fn stop(stops: &[(f32, Rgb)], at: f32) -> [f32; 3] {
    let k = stops.iter().position(|(s, _)| *s >= at).unwrap_or(4).max(1);
    let ((a, x), (b, y)) = (stops[k - 1], stops[k]);
    let f = clamp((at - a) / (b - a));
    std::array::from_fn(|i| x[i] as f32 + (y[i] as f32 - x[i] as f32) * f)
}

/// The lids at `u`: -1 at the corner by the nose, 1 at the outer one, which sits higher
pub(super) fn slant(u: f32) -> f32 {
    0.02 - 0.17 * u
}
pub(super) fn bow(u: f32) -> f32 {
    (1.0 - u * u).max(0.0)
}
pub(super) fn upper(u: f32, l: f32) -> f32 {
    let k = bow(u);
    slant(u) + 0.05 * k - (0.56 * k.powf(0.7 + 0.16 * u) * (1.0 + 0.3 * u) * (1.0 - 0.18 * k) + 0.05 * k) * l
}
pub(super) fn lower(u: f32, l: f32) -> f32 {
    let k = bow(u);
    slant(u) + 0.05 * k + (0.4 * k.powf(1.05) * (1.0 + 0.1 * u) - 0.05 * k) * (0.2 + l * 1.25).min(1.08) * (l * 5.0).min(1.0)
}

/// Characters that take one cell and can be seen
fn solid(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().filter(|c| !c.is_whitespace() && !c.is_control() && unicode_width::UnicodeWidthChar::width(*c) == Some(1))
}

pub struct Eye {
    pub cols: usize,
    pub rows: usize,
    /// Where the corners are, as a part of the height
    middle: f32,
    /// The text it is made of, line by line
    text: Vec<Vec<char>>,
    source: Vec<char>,
    next: usize,
    fresh: Vec<char>,
    pub fine: Option<Fine>,
}

/// Lines for a number of columns, with the brow above it and without
pub fn tall(cols: usize, brow: bool) -> usize {
    ((cols as f32 * if brow { 0.275 } else { 0.225 }).round() as usize).max(4)
}

impl Eye {
    /// `brow`: with the strokes above it. Without, it takes fewer lines
    pub fn new(cols: usize, brow: bool, text: &str) -> Eye {
        let rows = tall(cols, brow);
        let mut e = Eye { cols, rows, middle: if brow { 0.56 } else { 0.575 }, text: vec![vec![' '; cols]; rows], source: vec![], next: 0, fresh: vec![], fine: None };
        e.feed(text);
        e
    }
    /// As a picture where the terminal shows one: `cell` is the size of a character in points of it.
    pub fn best(cols: usize, brow: bool, text: &str, cell: Option<(u16, u16)>) -> Eye {
        let mut e = Eye::new(cols, brow || cell.is_some(), text);
        e.fine = cell.map(|cell| Fine::new(cols, e.rows, cell, text));
        e
    }

    /// The text it is made of from now on, shown at once.
    pub fn feed(&mut self, text: &str) {
        if let Some(f) = &mut self.fine {
            f.feed(text);
        }
        self.source = solid(text).collect();
        if self.source.len() < 8 {
            self.source.extend("reading_the_code_so_you_do_not_have_to".chars());
        }
        (self.next, self.fresh) = (0, vec![]);
        for _ in 0..self.rows {
            self.rise();
        }
    }
    /// More text, just written: it comes in next, from below.
    pub fn push(&mut self, text: &str) {
        if let Some(f) = &mut self.fine {
            f.push(text);
        }
        self.fresh.extend(solid(text));
        let keep = self.cols * self.rows * 2;
        if self.fresh.len() > keep {
            self.fresh.drain(..self.fresh.len() - keep);
        }
    }
    pub fn waiting(&self) -> bool {
        self.fine.as_ref().map_or(self.fresh.len() >= self.cols, Fine::waiting)
    }
    /// Everything moves up by one line, and the next one comes in from below.
    pub fn rise(&mut self) {
        if let Some(f) = &mut self.fine {
            f.rise();
        }
        let line: Vec<char> = if self.fresh.len() >= self.cols {
            let l: Vec<char> = self.fresh.drain(..self.cols).collect();
            self.source.extend(&l);
            let len = self.source.len();
            self.source.drain(..len.saturating_sub(3000));
            self.next = 0;
            l
        } else {
            (0..self.cols)
                .map(|_| {
                    self.next += 1;
                    self.source[(self.next - 1) % self.source.len()]
                })
                .collect()
        };
        self.text.remove(0);
        self.text.push(line);
    }

    pub fn draw(&self, p: &Pose, tone: Ink, look: &Look, depth: Depth) -> Vec<Line> {
        let (cols, rows) = (self.cols, self.rows);
        let w = cols as f32;
        let (a, cx, cy) = (w * 0.468, w * 0.505, rows as f32 * TALL * self.middle);
        let light = look.light;
        let rgb_of = |i: Ink, otherwise: [f32; 3]| match i {
            Ink::Rgb(r, g, b) => [r as f32, g as f32, b as f32],
            Ink::Ansi(1) => [205.0, 49.0, 49.0],
            Ink::Ansi(2) => [80.0, 190.0, 110.0],
            Ink::Ansi(3) => [225.0, 175.0, 50.0],
            Ink::Ansi(_) => [235.0, 110.0, 50.0],
            Ink::Plain => otherwise,
        };
        let ink = rgb_of(look.ink, if light { [40.0; 3] } else { [214.0; 3] });
        let tone = rgb_of(tone, ink);
        let slim = 0.09 + 0.3 * p.pupil;
        let sh = 0.8 + 0.06 * p.pupil;
        let wide = |lid: f32| (lid * (1.0 + 0.75 * (-p.y).max(0.0) - 0.16 * p.y.max(0.0))).clamp(0.0, 1.15);
        let (lid, open) = (wide(p.lid), wide(p.open));
        // where it looks: never so far that the pupil goes under a lid. Only a blink passes over it
        let u0 = p.x.clamp(-1.0, 1.0) * REACH;
        let (above, under) = (upper(u0, open) + 0.17 * (open * 2.0).min(1.0), lower(u0, open) - 0.15);
        let v0 = if above < under { (0.7 * slant(u0) + p.y.clamp(-1.0, 1.0) * RISE).clamp(above, under) } else { (above + under) / 2.0 };
        let (gx, gy) = (u0 / BALL, v0 / BALL);
        let gz = (1.0 - gx * gx - gy * gy).sqrt();
        let n = gx.hypot(gz);
        let (ix, iz) = (gz / n, -gx / n);
        let (jx, jy, jz) = (gy * iz, n, -gy * ix);

        // light and colour at one point, and whether it is the pupil
        let sample = |x: f32, y: f32| -> (f32, [f32; 3], bool) {
            let u = x / a;
            if !(-1.0..=1.0).contains(&u) {
                return (0.0, ink, false);
            }
            let (t, b, wing) = (upper(u, lid) * a, lower(u, lid) * a, bow(u).sqrt());
            if y > t && y < b {
                let depth = (y - t) / a;
                let shade = 0.2 + 0.8 * step(0.0, 0.16, depth);
                let (nx, ny) = (x / (a * BALL), y / (a * BALL));
                let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
                let mut v = (0.12 + 0.13 * nz * nz) * shade * (0.35 + 0.65 * wing);
                let mut c = ink;
                if nx * gx + ny * gy + nz * gz > 0.0 {
                    let (px, py) = ((nx * ix + nz * iz) * BALL / IRIS, (nx * jx + ny * jy + nz * jz) * BALL / IRIS);
                    let d = px.hypot(py);
                    if d < 1.0 {
                        let along = clamp(py.abs() / sh);
                        let side = slim * (1.0 - along * along).powf(0.75);
                        let out = px.abs() - side;
                        if out < 0.0 && along < 1.0 {
                            return (if light { 1.0 } else { 0.0 }, ink, true);
                        }
                        let rr = clamp(if along >= 1.0 { (d - sh) / (1.0 - sh) } else { out / ((1.0 - py * py).max(0.0).sqrt() - side).max(0.12) });
                        let turns = (py.atan2(px * 1.3) + p.spin) / std::f32::consts::TAU;
                        let ray = 0.7 * fibres(31, 1.3, turns + rr * 0.012) + 0.3 * fibres(79, 7.1, turns - rr * 0.02);
                        let glow = (px * 0.55 + py * 0.8).max(0.0);
                        v = (0.4 + 0.9 * ray * ray * ray + 0.6 * (-rr * 4.0).exp() + 0.5 * glow * glow) * (1.0 - 0.8 * step(0.8, 0.98, d)) * (0.3 + 0.7 * shade) * p.fire;
                        let (base, m, bright) = (burn(p, light, clamp(rr * 0.8 + (1.0 - ray) * 0.32)), p.tint * 0.86, 1.2 - 0.62 * rr);
                        c = std::array::from_fn(|i| base[i] + ((tone[i] * bright).min(255.0) - base[i]) * m);
                        // a window reflected in it: a character or two that catch the light
                        let shine = (1.0 - ((px + 0.43) / 0.25).hypot((py + 0.2) / 0.2).powi(2)).max(0.0).sqrt() * (depth / 0.05).min(1.0);
                        if shine > 0.2 {
                            v = if light { v * (1.0 - shine) } else { v.max(0.5 + 0.4 * shine) };
                            c = std::array::from_fn(|i| c[i] + (ink[i] - c[i]) * 0.75 * shine);
                        }
                    }
                }
                (v, c, false)
            } else if y <= t {
                // the brow presses down towards the nose
                let (up, ridge) = ((t - y) / a, 0.1 + 0.055 * (u + 1.0));
                let reach = ridge + 0.2 * (1.0 - 0.25 * u);
                (if up < reach { 0.5 * (fibres(61, 3.7, u * 0.36 + up * 0.55) - 0.3).max(0.0) * (1.0 - up / reach) * wing } else { 0.0 }, ink, false)
            } else {
                let down = (y - b) / a;
                (if down < 0.2 { 0.5 * (fibres(61, 3.7, 0.3 + u * 0.36 - down * 0.8) - 0.4).max(0.0) * (1.0 - down / 0.2) * wing } else { 0.0 }, ink, false)
            }
        };

        let shade = |c: [f32; 3], v: f32| {
            let m = mix(look.back, c.map(|x| x.clamp(0.0, 255.0) as u8), clamp(v).powf(0.8) as f64);
            Ink::Rgb(m[0], m[1], m[2])
        };
        let none = depth <= Depth::None;
        (0..rows)
            .map(|r| {
                let mut line = Line::new();
                for c in 0..cols {
                    let x = c as f32 + 0.5 - cx;
                    let there = clamp((p.here * 1.3 - grain(r * cols + c)) / 0.3);
                    let (mut v, mut rgb, mut hole) = (0.0, [0.0; 3], 0);
                    for (dx, dy) in [(-0.25, 0.5), (0.25, 0.5), (-0.25, 1.5), (0.25, 1.5)] {
                        let (sv, sc, sh) = sample(x + dx, r as f32 * TALL + dy - cy);
                        v += sv / 4.0;
                        hole += sh as u8;
                        for i in 0..3 {
                            rgb[i] += sc[i] * sv / 4.0;
                        }
                    }
                    if v > 0.0 {
                        rgb = rgb.map(|x| x / v);
                    }
                    // the edges of the lids, as fine lines of dots, eight in a character: the upper one is the brightest of all
                    let (mut dots, mut bright) = (0u32, 0.0f32);
                    for (i, bits) in [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]].into_iter().enumerate() {
                        let u = (c as f32 + 0.25 + 0.5 * i as f32 - cx) / a;
                        if u.abs() > 1.0 {
                            continue;
                        }
                        let at = |y: f32| (y * a + cy) / TALL - r as f32;
                        let (t, b) = (at(upper(u, lid)), at(lower(u, lid)));
                        for (k, bit) in bits.into_iter().enumerate() {
                            let y = (k as f32 + 0.5) / 4.0;
                            if (y - t).abs() < 0.13 + 0.1 * bow(u) {
                                (dots, bright) = (dots | bit, bright.max(0.95 - 0.25 * u.abs()));
                            } else if (y - b).abs() < 0.126 && b - t > 0.3 {
                                (dots, bright) = (dots | bit, bright.max(0.55));
                            }
                        }
                    }
                    let edge = char::from_u32(0x2800 + dots).filter(|_| dots > 0).map(|g| (g, bright));
                    let v = v * there;
                    match edge.filter(|_| there > 0.5) {
                        Some((g, l)) => line.push(g.to_string(), if none { Style::default() } else { Style::new(shade(ink, l)) }),
                        None if hole >= 3 && !light => line.push(" ", Style::default()),
                        None if hole >= 3 => line.push("█", Style::new(shade(ink, 0.95))),
                        None if v < 0.05 => line.push(" ", Style::default()),
                        // without colour the light is in the shape of the characters
                        None if none => line.push([' ', '.', ':', '-', '=', '+', '*', '%', '#', '@'][((clamp(v * 1.15) * 9.0) as usize).min(9)].to_string(), Style::default()),
                        None => {
                            let s = Style::new(shade(rgb, v));
                            line.push(self.text[r][c].to_string(), if v > 0.55 { s.bold() } else { s });
                        }
                    }
                }
                line
            })
            .collect()
    }
}

/// The eye in five characters, for small windows and the status line.
pub fn small(p: &Pose, tone: Ink, calm: Ink, look: &Look) -> Line {
    let at = ((p.x.clamp(-1.0, 1.0) + 1.0) * 1.49) as usize;
    let mut line = Line::of("‹", look.quiet());
    for i in 0..3 {
        let shut = p.lid < 0.12;
        let c = if shut {
            '─'
        } else if i == at {
            if p.pupil > 0.55 { '●' } else { '◉' }
        } else if p.lid < 0.4 {
            '_'
        } else {
            ' '
        };
        let iris = if p.tint > 0.5 { tone } else { calm };
        line.push(c.to_string(), if i == at && !shut { Style::new(iris).bold() } else { look.dim() });
    }
    line.add("›", look.quiet())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::themes;

    fn awake() -> Pose {
        Pose { lid: 0.6, open: 0.6, here: 1.0, fire: 1.0, ..Pose::default() }
    }
    /// The middle of the dark slit
    fn pupil(e: &Eye, p: &Pose) -> f32 {
        let look = themes::named("ryu").unwrap().look(false);
        let (mut sum, mut n) = (0.0, 0.0);
        for l in e.draw(p, look.ember, &look, Depth::None) {
            let cells: Vec<char> = l.text().chars().collect();
            for i in 2..cells.len() - 2 {
                if cells[i] == ' ' && ("+*%#@".contains(cells[i - 1]) || "+*%#@".contains(cells[i + 1])) {
                    (sum, n) = (sum + i as f32, n + 1.0);
                }
            }
        }
        sum / n
    }

    #[test]
    fn looks_where_it_is_told() {
        let e = Eye::new(44, true, "abc");
        let (l, m, r) = (pupil(&e, &Pose { x: -0.8, ..awake() }), pupil(&e, &awake()), pupil(&e, &Pose { x: 0.8, ..awake() }));
        assert!(l + 4.0 < m && m + 4.0 < r, "{l} {m} {r}");
    }

    #[test]
    fn always_the_same_size_and_gone_when_gone() {
        let look = Look::terminal(false);
        for cols in [16, 26, 44] {
            let e = Eye::new(cols, cols > 30, "x");
            for p in [Pose::default(), awake(), Pose { lid: 0.0, ..awake() }, Pose { x: 1.0, y: -1.0, lid: 1.2, open: 1.2, pupil: 1.0, ..awake() }] {
                let l = e.draw(&p, look.bad, &look, Depth::True);
                assert!(l.len() == tall(cols, cols > 30) && l.iter().all(|l| l.width() == cols));
            }
            assert!(e.draw(&Pose::default(), look.bad, &look, Depth::True).iter().all(|l| l.text().trim().is_empty()));
        }
        assert_eq!(small(&awake(), look.ok, look.ember, &look).width(), 5);
    }

    /// The middle of all coloured characters, which is the iris
    fn shown(s: Stance, light: bool, depth: Depth) -> [f64; 3] {
        let (look, c) = (themes::named(if light { "whitegold" } else { "ryu" }).unwrap().look(light), colour(s));
        let p = Pose { green: (c.iris == Iris::Green) as u8 as f32, grey: (c.iris == Iris::Grey) as u8 as f32, tint: c.heat, lid: 0.9, open: 0.9, ..awake() };
        let (mut sum, mut n) = ([0.0; 3], 0.0);
        for (_, s) in Eye::new(44, true, "abc").draw(&p, c.flare(light), &look, depth).into_iter().flat_map(|l| l.0) {
            if let Ink::Rgb(r, g, b) = s.fg {
                let (max, min) = (r.max(g).max(b), r.min(g).min(b));
                if max - min > 40 || c.iris == Iris::Grey {
                    sum = [sum[0] + r as f64, sum[1] + g as f64, sum[2] + b as f64];
                    n += 1.0;
                }
            }
        }
        assert!(n > 20.0, "{s:?}: {n}");
        sum.map(|v| v / n)
    }

    #[test]
    fn the_colour_says_what_the_switch_is_at() {
        for light in [false, true] {
            let [on, off, stronger, unknown] = [Stance::On, Stance::Off, Stance::Stronger, Stance::Unknown].map(|s| shown(s, light, Depth::True));
            assert!(on[1] > on[0] && on[1] > on[2], "refusals on is green: {on:?}");
            assert!(off[0] > off[1] * 1.3 && stronger[0] / stronger[1] > off[0] / off[1] * 1.2, "off is amber, stronger is redder: {off:?} {stronger:?}");
            assert!((unknown[0] - unknown[2]).abs() < 25.0, "nothing is known, so no colour is shown: {unknown:?}");
        }
    }
}
