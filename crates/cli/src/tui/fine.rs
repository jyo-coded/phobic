//! The eye as a picture, for terminals that can show one between the lines of text (Windows Terminal from 1.22 on): the
//! eye of the desktop app, made of letters far smaller than the terminal's own. The painter is the one of the desktop app
//! (packages/eye/src/eye.ts), point by point; the picture is sent as Sixel, which is plain text for the terminal.
//!
//! How it stays cheap: light and colour are worked out once for each small letter. Then every point gets the light of its
//! letter where the letter has a stroke, and a faint glow elsewhere. Nothing is sent while nothing moves.

use std::sync::LazyLock;

use ab_glyph::{Font, FontRef, Glyph, PxScale, ScaleFont};

use super::eye::{bow, burn, clamp, fibres, grain, lower, slant, step, upper, Pose};
use super::themes::{mix, Rgb};

/// The code font of the desktop eye, cut down to the letters that are used (assets/letters.py)
static LETTERS: LazyLock<[FontRef<'static>; 2]> = LazyLock::new(|| [FontRef::try_from_slice(include_bytes!("../../assets/letters-400.ttf")).expect("letters"), FontRef::try_from_slice(include_bytes!("../../assets/letters-700.ttf")).expect("letters")]);

const IRIS: f32 = 0.43;
const REACH: f32 = 0.52;
const RISE: f32 = 0.2;
const BALL: f32 = 1.06;

pub struct Fine {
    /// In points
    pub w: usize,
    pub h: usize,
    cols: usize,
    rows: usize,
    cw: f32,
    ch: usize,
    /// The text as it is drawn, in a thin and a bold hand: how much of each point is covered
    hands: [Vec<u8>; 2],
    source: Vec<char>,
    next: usize,
    fresh: Vec<char>,
    last: Option<([i32; 12], [u8; 7])>,
    text: u32,
    /// The picture as the terminal wants it, and how many there have been
    pub sixel: String,
    pub id: u64,
}

impl Fine {
    /// `cell`: how large a character of the terminal is, in points of a picture
    pub fn new(cols: usize, rows: usize, cell: (u16, u16), text: &str) -> Fine {
        let (w, h) = (cols * cell.0 as usize, rows * cell.1 as usize);
        let ch = (cell.1 as f32 * 0.34).round().clamp(6.0, 14.0) as usize;
        let cw = {
            let f = &LETTERS[0];
            f.as_scaled(scale(f, ch)).h_advance(f.glyph_id('0'))
        };
        let (n, rows) = ((w as f32 / cw).ceil() as usize, h.div_ceil(ch));
        let mut f = Fine { w, h, cols: n, rows, cw, ch, hands: [vec![0; w * rows * ch], vec![0; w * rows * ch]], source: vec!['.'], next: 0, fresh: vec![], last: None, text: 0, sixel: String::new(), id: 0 };
        f.feed(text);
        f
    }

    /// The text it is made of, over and over.
    pub fn feed(&mut self, text: &str) {
        self.source = text.chars().filter(char::is_ascii_graphic).collect();
        if self.source.is_empty() {
            self.source.push('.');
        }
        (self.next, self.fresh) = (0, vec![]);
        for _ in 0..self.rows {
            self.rise();
        }
    }
    /// More text, just written: it comes in next, from below.
    pub fn push(&mut self, text: &str) {
        self.fresh.extend(text.chars().filter(char::is_ascii_graphic));
        let extra = self.fresh.len().saturating_sub(40 * self.cols);
        self.fresh.drain(..extra);
    }
    pub fn waiting(&self) -> bool {
        self.fresh.len() >= self.cols
    }

    /// Everything moves up by one line, and the next one comes in from below.
    pub fn rise(&mut self) {
        let line: Vec<char> = if self.waiting() {
            let l: Vec<char> = self.fresh.drain(..self.cols).collect();
            self.source.extend(&l);
            let extra = self.source.len().saturating_sub(4000);
            self.source.drain(..extra);
            self.next = 0;
            l
        } else {
            let from = self.next;
            self.next = (self.next + self.cols) % self.source.len();
            (0..self.cols).map(|i| self.source[(from + i) % self.source.len()]).collect()
        };
        let (w, ch, at) = (self.w, self.ch, self.w * (self.rows - 1) * self.ch);
        for (hand, font) in self.hands.iter_mut().zip(LETTERS.iter()) {
            hand.copy_within(w * ch.., 0);
            hand[at..].fill(0);
            let s = scale(font, ch);
            for (i, c) in line.iter().enumerate() {
                let g: Glyph = font.glyph_id(*c).with_scale_and_position(s, ab_glyph::point(i as f32 * self.cw, 0.8 * ch as f32));
                let Some(o) = font.outline_glyph(g) else { continue };
                let b = o.px_bounds();
                let (x0, y0) = (b.min.x as i32, b.min.y as i32);
                o.draw(|x, y, cover| {
                    let (x, y) = (x as i32 + x0, y as i32 + y0);
                    if (0..w as i32).contains(&x) && (0..ch as i32).contains(&y) {
                        let p = &mut hand[at + y as usize * w + x as usize];
                        *p = (*p as f32 + cover * 255.0 * 1.3).min(255.0) as u8; // so small, strokes need to be a little stronger
                    }
                });
            }
        }
        self.text += 1;
    }

    /// Draws it, unless nothing anyone could see has changed. Returns whether there is a new picture.
    pub fn draw(&mut self, p: &Pose, tone: Rgb, ink: Rgb, back: Rgb, light: bool) -> bool {
        let pose = [p.lid, p.open, p.x, p.y, p.pupil, p.green, p.grey, p.tint, p.fire, p.spin, p.here].map(|v| (v * 130.0).round() as i32);
        let key = (std::array::from_fn(|i| if i < 11 { pose[i] } else { self.text as i32 }), [tone[0] >> 2, tone[1] >> 2, tone[2] >> 2, ink[0], ink[1], back[0], light as u8]);
        if self.last == Some(key) {
            return false;
        }
        self.last = Some(key);
        let points = self.paint(p, tone, ink, light);
        self.sixel = sixel(&points, self.w, back);
        self.id += 1;
        true
    }

    /// Red, green, blue and strength of every point.
    fn paint(&self, p: &Pose, tone: Rgb, ink: Rgb, light: bool) -> Vec<[f32; 4]> {
        let Fine { w, h, cols, rows, cw, ch, hands, .. } = self;
        let (w, h, cols, rows, cw, ch) = (*w, *h, *cols, *rows, *cw, *ch as f32);
        let (ink, tone) = (ink.map(f32::from), tone.map(f32::from));
        let a = (w as f32 * 0.452).min(h as f32 * 0.807);
        let (cx, cy) = (w as f32 * 0.505, h as f32 * 0.565);
        let slim = 0.07 + 0.3 * p.pupil; // the slit, in radii of the iris
        let sh = 0.8 + 0.06 * p.pupil;
        let wide = |lid: f32| (lid * (1.0 + 0.75 * (-p.y).max(0.0) - 0.16 * p.y.max(0.0))).clamp(0.0, 1.15);
        let (lid, open, edge) = (wide(p.lid), wide(p.open), ch * 0.72);

        // where it looks: never so far that the pupil goes under a lid. Only a blink passes over it
        let u0 = p.x.clamp(-1.0, 1.0) * REACH;
        let (above, under) = (upper(u0, open) + 0.17 * (open * 2.0).min(1.0), lower(u0, open) - 0.15);
        let v0 = if above < under { (0.7 * slant(u0) + p.y.clamp(-1.0, 1.0) * RISE).clamp(above, under) } else { (above + under) / 2.0 };
        let (gx, gy) = (u0 / BALL, v0 / BALL);
        let gz = (1.0 - gx * gx - gy * gy).sqrt();
        let n = gx.hypot(gz);
        let (ix, iz) = (gz / n, -gx / n);
        let (jx, jy, jz) = (gy * iz, n, -gy * ix);
        let (px0, py0) = (cx + u0 * a, cy + v0 * a);

        // ---------------------------------------------------------------- light and colour of every letter
        let mut cells = vec![[0.0f32; 4]; cols * rows];
        for c in 0..cols {
            let x = (c as f32 + 0.5) * cw - cx;
            let u = x / a;
            if !(-1.0..=1.0).contains(&u) {
                continue;
            }
            let (t, b, wing) = (cy + upper(u, lid) * a, cy + lower(u, lid) * a, bow(u).sqrt());
            for r in 0..rows {
                let y = (r as f32 + 0.5) * ch;
                let (mut v, mut rgb) = (0.0f32, ink);
                if y > t && y < b {
                    // under the lids: hardly any white, deep in the shadow of the brow
                    let depth = (y - t) / a;
                    let shade = 0.16 + 0.84 * step(0.0, 0.2, depth);
                    let (nx, ny) = (x / (a * BALL), (y - cy) / (a * BALL));
                    let nz = (1.0 - nx * nx - ny * ny).max(0.0).sqrt();
                    v = (0.07 + 0.11 * nz * nz) * shade * (0.35 + 0.65 * wing);
                    let (px, py) = ((nx * ix + nz * iz) * BALL / IRIS, (nx * jx + ny * jy + nz * jz) * BALL / IRIS);
                    let d = px.hypot(py);
                    if nx * gx + ny * gy + nz * gz > 0.0 && d < 1.0 {
                        // how far this is outside of the slit; the fibres run away from it, not from a point
                        let along = clamp(py.abs() / sh);
                        let side = slim * (1.0 - along * along).powf(0.9);
                        let out = px.abs() - side;
                        let rr = clamp(if along >= 1.0 { (d - sh) / (1.0 - sh) } else { out / ((1.0 - py * py).max(0.0).sqrt() - side).max(0.12) });
                        if out < 0.0 && along < 1.0 {
                            v = if light { 1.0 } else { 0.0 }; // on paper the pupil is ink, not a gap
                        } else {
                            let turns = (py.atan2(px * 1.3) + p.spin) / std::f32::consts::TAU;
                            let rim = step(0.8, 0.95, d);
                            let ray = 0.7 * fibres(31, 1.3, turns + rr * 0.012) + 0.3 * fibres(79, 7.1, turns - rr * 0.02);
                            let glow = (px * 0.55 + py * 0.8).max(0.0);
                            v = (0.24 + 1.2 * ray * ray * ray + 0.7 * (-rr * 5.5).exp() + 0.6 * glow * glow) * (1.0 - 0.94 * rim) * (0.2 + 0.8 * shade) * p.fire;
                            let (base, m, bright) = (burn(p, light, clamp(rr * 0.8 + (1.0 - ray) * 0.32)), p.tint * 0.86, 1.2 - 0.62 * rr);
                            rgb = std::array::from_fn(|i| base[i] + ((tone[i] * bright).min(255.0) - base[i]) * m);
                            // a window reflected in it: a few letters that catch the light, strongest in the middle
                            let shine = (1.0 - ((px + 0.43) / 0.27).hypot((py + 0.2) / 0.17).powi(2)).max(0.0).sqrt() * (depth / 0.05).min(1.0);
                            if shine > 0.1 {
                                v = if light { v * (1.0 - shine) } else { v.max(0.42 + 0.46 * shine) };
                                rgb = std::array::from_fn(|i| rgb[i] + (ink[i] - rgb[i]) * 0.92 * shine);
                            }
                        }
                    }
                } else if y <= t {
                    // the brow presses down towards the nose: a ridge, and coarse strokes that fan out above it
                    let up = (t - y) / a;
                    let ridge = 0.1 + 0.055 * (u + 1.0);
                    let reach = ridge + 0.2 * (1.0 - 0.25 * u);
                    v = (0.62 - 0.2 * u) * wing.sqrt() * (1.0 - (up - ridge).abs() / (0.045 - 0.012 * u)).max(0.0);
                    if up > ridge && up < reach {
                        v = v.max(1.15 * (fibres(61, 3.7, u * 0.36 + up * 0.55) - 0.4).max(0.0) * (1.0 - (up - ridge) / (reach - ridge)) * wing);
                    }
                } else {
                    let down = (y - b) / a;
                    if down < 0.2 {
                        v = 0.75 * (fibres(61, 3.7, 0.3 + u * 0.36 - down * 0.8) - 0.45).max(0.0) * (1.0 - down / 0.2) * wing;
                    }
                }
                // the edges of the lids are wet: the upper one is the brightest line of all
                v = v.max((1.0 - (y - t).abs() / edge) * (0.5 + 0.45 * wing)).max((1.0 - (y - b).abs() / edge) * 0.6 * (0.4 + 0.6 * wing));
                v *= clamp((p.here * 1.3 - grain(r * cols + c)) / 0.3);
                if v >= 0.035 {
                    cells[r * cols + c] = [rgb[0], rgb[1], rgb[2], clamp(v).powf(1.05)];
                }
            }
        }

        // ---------------------------------------------------------------- strokes, and the same light between them, soft and faint
        let faint = if light { 0.24 } else { 0.34 };
        let mut out = vec![[0.0f32; 4]; w * h];
        for y in 0..h {
            let r = ((y as f32 / ch) as usize).min(rows - 1);
            let q = ((y as f32 + 0.5) / ch - 0.5).max(0.0);
            let (r0, f) = ((q as usize).min(rows - 1), q.fract());
            let r1 = (r0 + 1).min(rows - 1);
            for x in 0..w {
                let over = (((x as f32 + 0.5) / cw) as usize).min(cols - 1);
                let cell = cells[r * cols + over];
                let q = ((x as f32 + 0.5) / cw - 0.5).max(0.0);
                let (c0, g) = ((q as usize).min(cols - 1), q.fract());
                let c1 = (c0 + 1).min(cols - 1);
                let mut soft = [0.0f32; 4];
                for (cell, part) in [(cells[r0 * cols + c0], (1.0 - f) * (1.0 - g)), (cells[r0 * cols + c1], (1.0 - f) * g), (cells[r1 * cols + c0], f * (1.0 - g)), (cells[r1 * cols + c1], f * g)] {
                    let k = cell[3] * part;
                    for i in 0..3 {
                        soft[i] += cell[i] * k;
                    }
                    soft[3] += k;
                }
                if cell[3] == 0.0 && soft[3] == 0.0 {
                    continue;
                }
                let stroke = cell[3] * hands[(cell[3] > 0.5) as usize][y * w + x] as f32 / 255.0;
                let rest = faint * (1.0 - stroke);
                let alpha = stroke + soft[3] * rest;
                if alpha > 0.004 {
                    out[y * w + x] = [(cell[0] * stroke + soft[0] * rest) / alpha, (cell[1] * stroke + soft[1] * rest) / alpha, (cell[2] * stroke + soft[2] * rest) / alpha, alpha];
                }
            }
        }

        // ---------------------------------------------------------------- what has exact edges
        let r = IRIS * a;
        let between = |x: f32| { let u = (x - cx) / a; (-1.0..=1.0).contains(&u).then(|| (cy + upper(u, lid) * a, cy + lower(u, lid) * a)) };
        // how much of the point row `y` lies between two heights
        let part = |y: usize, from: f32, to: f32| (to.min(y as f32 + 1.0) - from.max(y as f32)).clamp(0.0, 1.0);
        if p.lid > 0.06 && p.here > 0.5 {
            let core = { let c = burn(p, light, 0.125); let t = p.tint; std::array::from_fn::<f32, 3, _>(|i| c[i] + (tone[i] - c[i]) * t) };
            for x in 0..w {
                let Some((top, low)) = between(x as f32 + 0.5) else { continue };
                for y in (top.max(0.0) as usize)..(low.ceil().max(0.0) as usize).min(h) {
                    let inside = part(y, top, low);
                    let (dx, dy) = (x as f32 + 0.5 - px0, y as f32 + 0.5 - py0);
                    let o = &mut out[y * w + x];
                    // its colour glows behind all of it
                    let glow = 0.16 * p.fire * (1.0 - clamp((dx.hypot(dy) - r * 0.1) / (r * 1.15))) * inside;
                    if glow > 0.004 {
                        under_it(o, core, glow);
                    }
                    // letters have corners, a slit has none: it is cut out along its exact edge
                    let q = dy / (sh * r * jy);
                    if q.abs() < 1.0 {
                        let half = slim * (1.0 - q * q).powf(0.9) * r * ix;
                        let cut = (half.min(dx + 0.5) - (-half).max(dx - 0.5)).clamp(0.0, 1.0) * inside;
                        if light {
                            over_it(o, ink, 0.9 * cut);
                        } else {
                            o[3] *= 1.0 - cut;
                        }
                    }
                }
            }
        }
        if p.here > 0.5 {
            // the edges of the lids, drawn as blades: thin at the corners, with a hook at the inner one
            for x in 0..w {
                let u = (x as f32 + 0.5 - cx) / a;
                if !(-1.0..=1.0).contains(&u) {
                    continue;
                }
                let k = bow(u);
                for (f, thick, alpha) in [(upper(u, lid), 0.034, 0.85), (upper(u, lid) - (0.1 + 0.055 * (u + 1.0)) * k.powf(0.2), 0.014, 0.3), (lower(u, lid), -0.012, 0.5)] {
                    let (one, two) = (cy + f * a, cy + (f - thick * k.sqrt() * (1.2 - 0.3 * u)) * a);
                    let (from, to) = (one.min(two), one.max(two));
                    for y in (from.max(0.0) as usize)..(to.ceil().max(0.0) as usize).min(h) {
                        over_it(&mut out[y * w + x], ink, alpha * p.here * part(y, from, to));
                    }
                }
            }
            let hook = [(cx - a, cy + slant(-1.0) * a), (cx - a * 1.1, cy + (slant(-1.0) + 0.13) * a), (cx - a * 0.965, cy + lower(-0.965, lid) * a)];
            let side = |p: (f32, f32), q: (f32, f32), x: f32, y: f32| (q.0 - p.0) * (y - p.1) - (q.1 - p.1) * (x - p.0);
            for y in (hook[0].1.max(0.0) as usize)..((hook[1].1 + 1.0).max(0.0) as usize).min(h) {
                for x in (hook[1].0.max(0.0) as usize)..((hook[2].0 + 1.0).max(0.0) as usize).min(w) {
                    let hit = (0..16).filter(|s| { let (x, y) = (x as f32 + (s % 4) as f32 / 4.0 + 0.125, y as f32 + (s / 4) as f32 / 4.0 + 0.125); let d = [side(hook[0], hook[1], x, y), side(hook[1], hook[2], x, y), side(hook[2], hook[0], x, y)]; d.iter().all(|v| *v >= 0.0) || d.iter().all(|v| *v <= 0.0) }).count();
                    over_it(&mut out[y * w + x], ink, 0.5 * p.here * hit as f32 / 16.0);
                }
            }
        }
        out
    }
}

/// The size at which lines are `ch` points apart
fn scale(f: &FontRef, ch: usize) -> PxScale {
    PxScale::from(ch as f32 / 1.04 * f.height_unscaled() / f.units_per_em().unwrap_or(1000.0))
}
fn over_it(o: &mut [f32; 4], c: [f32; 3], alpha: f32) {
    let all = alpha + o[3] * (1.0 - alpha);
    if all > 0.0 {
        *o = [(c[0] * alpha + o[0] * o[3] * (1.0 - alpha)) / all, (c[1] * alpha + o[1] * o[3] * (1.0 - alpha)) / all, (c[2] * alpha + o[2] * o[3] * (1.0 - alpha)) / all, all];
    }
}
fn under_it(o: &mut [f32; 4], c: [f32; 3], alpha: f32) {
    let rest = alpha * (1.0 - o[3]);
    let all = o[3] + rest;
    *o = [(o[0] * o[3] + c[0] * rest) / all, (o[1] * o[3] + c[1] * rest) / all, (o[2] * o[3] + c[2] * rest) / all, all];
}

/// The picture as Sixel: six rows at a time, one colour after the other. Points as dark as the background stay open, so
/// that whatever your terminal has there shines through.
fn sixel(points: &[[f32; 4]], w: usize, back: Rgb) -> String {
    use std::fmt::Write;
    // steps that are finer where it is dark, as the eye sees them. Fewer of them if there are too many colours
    let pick = |steps: f32| -> Option<(Vec<u8>, Vec<[f32; 3]>)> {
        let (mut seen, mut colours, mut map) = (vec![0u8; 4096], vec![], vec![0u8; points.len()]);
        for (p, m) in points.iter().zip(&mut map) {
            let c = mix(back, [p[0], p[1], p[2]].map(|v| v.clamp(0.0, 255.0) as u8), p[3].min(1.0) as f64);
            if p[3] < 0.05 || (0..3).map(|i| c[i].abs_diff(back[i]) as u32).sum::<u32>() < 12 {
                continue;
            }
            let level = c.map(|v| (v as f32 / 255.0).sqrt() * steps).map(f32::round);
            let at = (level[0] as usize) << 8 | (level[1] as usize) << 4 | level[2] as usize;
            if seen[at] == 0 {
                if colours.len() == 250 {
                    return None;
                }
                colours.push(level.map(|l| (l / steps).powi(2) * 100.0));
                seen[at] = colours.len() as u8;
            }
            *m = seen[at];
        }
        Some((map, colours))
    };
    let Some((map, colours)) = [15.0, 12.0, 9.0, 6.0].into_iter().find_map(pick) else { return String::new() };
    let h = points.len() / w;
    let mut out = format!("\x1bP0;1;0q\"1;1;{w};{h}");
    for (i, c) in colours.iter().enumerate() {
        let _ = write!(out, "#{};2;{:.0};{:.0};{:.0}", i + 1, c[0], c[1], c[2]);
    }
    let mut masks = vec![0u8; w * (colours.len() + 1)];
    for band in map.chunks(w * 6) {
        let mut used = vec![false; colours.len() + 1];
        for (y, row) in band.chunks(w).enumerate() {
            for (x, c) in row.iter().enumerate().filter(|(_, c)| **c > 0) {
                masks[*c as usize * w + x] |= 1 << y;
                used[*c as usize] = true;
            }
        }
        let mut first = true;
        for c in (1..used.len()).filter(|c| used[*c]) {
            let _ = write!(out, "{}#{c}", if std::mem::take(&mut first) { "" } else { "$" });
            let row = &mut masks[c * w..(c + 1) * w];
            let end = row.iter().rposition(|m| *m > 0).unwrap_or(0) + 1;
            let mut x = 0;
            while x < end {
                let n = row[x..end].iter().take_while(|m| **m == row[x]).count();
                let s = (63 + row[x]) as char;
                if n > 3 {
                    let _ = write!(out, "!{n}{s}");
                } else {
                    (0..n).for_each(|_| out.push(s));
                }
                x += n;
            }
            row.fill(0);
        }
        out.push('-');
    }
    out.push_str("\x1b\\");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn awake() -> Pose {
        Pose { lid: 0.62, open: 0.62, here: 1.0, fire: 1.0, pupil: 0.2, grey: 0.0, green: 1.0, ..Pose::default() }
    }

    #[test]
    fn only_what_changes_is_drawn() {
        let mut f = Fine::new(31, 9, (10, 20), "fn main() { println!(\"hello\"); }");
        let draw = |f: &mut Fine, p: &Pose| f.draw(p, [184, 226, 96], [222, 214, 190], [11, 11, 11], false);
        assert!(draw(&mut f, &awake()) && !draw(&mut f, &awake()), "the same picture is not made twice");
        assert!(draw(&mut f, &Pose { x: 0.3, ..awake() }));
        f.rise();
        assert!(draw(&mut f, &Pose { x: 0.3, ..awake() }), "new letters");
        assert!(f.sixel.starts_with("\x1bP0;1;0q\"1;1;310;180#1;2;") && f.sixel.ends_with("\x1b\\") && f.sixel.len() < 90_000, "{}", f.sixel.len());
        assert!(f.sixel[2..f.sixel.len() - 2].bytes().all(|b| (0x20..0x7f).contains(&b)), "nothing in it but the picture");
    }

    #[test]
    fn the_iris_is_green_and_the_slit_is_open() {
        let f = Fine::new(40, 12, (10, 20), "let x = 1;");
        let (w, out) = (f.w, f.paint(&awake(), [184, 226, 96], [222, 214, 190], false));
        let (cx, cy) = ((w as f32 * 0.505) as usize, (f.h as f32 * 0.565) as usize);
        assert!(out[cy * w + cx][3] < 0.05, "the pupil is a hole");
        let (mut sum, mut n) = ([0.0; 3], 0.0);
        for x in cx + 14..cx + 50 {
            let p = out[(cy + 8) * w + x];
            for i in 0..3 {
                sum[i] += p[i] * p[3];
            }
            n += p[3];
        }
        assert!(n > 3.0 && sum[1] > sum[0] && sum[1] > sum[2] * 1.4, "{sum:?} {n}");
    }
}
