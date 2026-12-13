//! The 28 themes of the desktop's optional look, read from its own file, so there is one list of them. Here they colour
//! text on the background of your terminal, so every colour is moved until it can be read on that.

use std::sync::OnceLock;

use super::style::{Ink, Style};

const SOURCE: &str = include_str!("../../../../packages/eye/src/themes.ts");

pub type Rgb = [u8; 3];

#[derive(Clone, Debug)]
pub struct Theme {
    pub name: String,
    pub light: bool,
    bg: Rgb,
    fg: Rgb,
    accent: Rgb,
    /// Keyword, string, number, function, type, comment
    code: Vec<Rgb>,
    rest: Vec<Rgb>,
}

/// The colours everything is drawn with
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub ink: Ink,
    pub soft: Ink,
    pub faint: Ink,
    pub accent: Ink,
    pub ok: Ink,
    pub need: Ink,
    pub bad: Ink,
    pub ember: Ink,
    /// Behind what you wrote
    pub raised: Ink,
    pub line: Ink,
    /// Behind the words a change adds and takes away
    pub plus: Ink,
    pub minus: Ink,
    pub code: [Ink; 6],
    /// What the terminal behind it looks like, as far as anyone knows
    pub back: Rgb,
    pub light: bool,
}

fn luminance(c: Rgb) -> f64 {
    let f = |v: u8| { let v = v as f64 / 255.0; if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
    0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2])
}
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}
pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    std::array::from_fn(|i| (a[i] as f64 + (b[i] as f64 - a[i] as f64) * t).round() as u8)
}
fn readable(c: Rgb, on: &[Rgb], least: f64, to: Rgb) -> Rgb {
    (0..25).map(|i| mix(c, to, i as f64 * 0.04)).find(|x| on.iter().all(|b| contrast(*x, *b) >= least)).unwrap_or(to)
}
fn hue(c: Rgb) -> (f64, f64) {
    let [r, g, b] = c.map(|v| v as f64);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 { 0.0 } else if max == r { (g - b) / d } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    ((h * 60.0).rem_euclid(360.0), if max > 0.0 { d / max } else { 0.0 })
}
fn hex(s: &str) -> Option<Rgb> {
    let n = u32::from_str_radix(s, 16).ok().filter(|_| s.len() == 6)?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

pub fn all() -> &'static [Theme] {
    static ALL: OnceLock<Vec<Theme>> = OnceLock::new();
    ALL.get_or_init(|| {
        let table = SOURCE.split("const TABLE = `").nth(1).and_then(|t| t.split('`').next()).unwrap_or_default();
        table
            .lines()
            .filter_map(|l| {
                let mut words = l.split_whitespace();
                let name = words.next()?.to_string();
                let c: Vec<Rgb> = words.map(hex).collect::<Option<_>>()?;
                (c.len() >= 9).then(|| Theme { name, light: luminance(c[0]) > 0.35, bg: c[0], fg: c[1], accent: c[2], code: c[3..9].to_vec(), rest: c[9..].to_vec() })
            })
            .collect()
    })
}

/// By its name, or by the beginning of it if that is enough.
pub fn named(name: &str) -> Option<&'static Theme> {
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        return None;
    }
    let hits: Vec<_> = all().iter().filter(|t| t.name.starts_with(&name)).collect();
    all().iter().find(|t| t.name == name).or(if hits.len() == 1 { hits.first().copied() } else { None })
}

impl Theme {
    /// Its colours on a background: its own if the terminal is as light or dark as the theme, else a usual one.
    pub fn look(&self, light: bool) -> Look {
        let end: Rgb = if light { [0, 0, 0] } else { [255, 255, 255] };
        let same = light == self.light;
        let back = if same { self.bg } else if light { [250, 250, 248] } else { [12, 12, 12] };
        let fg = if same { self.fg } else { mix(self.fg, end, 0.82) };
        // terminals are rarely exactly the theme's background, so the colours have to hold on a usual one too
        let usual: Rgb = if light { [255, 255, 255] } else { [18, 18, 18] };
        let raised = mix(back, fg, 0.09);
        let on = [back, usual, raised];
        let read = |c: Rgb, least: f64| readable(readable(c, &on, least, fg), &on, least, end);
        let meaning = |from: f64, to: f64, best: f64, dark: &str, paper: &str| {
            let far = |c: &Rgb| { let h = hue(*c).0; (h - best).abs().min((h + 360.0 - best).abs()) };
            let fits = |c: &&Rgb| { let (h, s) = hue(**c); s > 0.38 && ((h >= from && h <= to) || (h + 360.0 >= from && h + 360.0 <= to)) };
            let own = self.rest.iter().chain(&self.code).chain([&self.accent]).filter(fits).min_by(|a, b| far(a).total_cmp(&far(b))).copied();
            readable(own.unwrap_or_else(|| hex(if light { paper } else { dark }).unwrap()), &on, 4.5, end)
        };
        let i = |c: Rgb| Ink::Rgb(c[0], c[1], c[2]);
        let (ok, bad) = (meaning(95.0, 176.0, 145.0, "88c6a3", "20664a"), meaning(338.0, 372.0, 354.0, "e0637c", "a82644"));
        Look {
            ink: i(readable(fg, &on, 7.0, end)),
            soft: i(read(mix(fg, back, 0.3), 5.6)),
            faint: i(read(mix(fg, back, 0.55), 4.0)),
            accent: i(read(self.accent, 4.5)),
            ok: i(ok),
            need: i(meaning(37.0, 62.0, 46.0, "e3b130", "7d5a00")),
            bad: i(bad),
            ember: i(meaning(13.0, 35.0, 22.0, "e8824f", "a3441f")),
            raised: i(raised),
            line: i(mix(back, fg, 0.24)),
            plus: i(mix(back, ok, 0.26)),
            minus: i(mix(back, bad, 0.26)),
            code: std::array::from_fn(|k| i(read(self.code[k], 4.5))),
            back,
            light,
        }
    }
}

impl Look {
    /// The colours your terminal has anyway.
    pub fn terminal(light: bool) -> Look {
        let a = Ink::Ansi;
        Look { ink: Ink::Plain, soft: Ink::Plain, faint: a(8), accent: a(6), ok: a(2), need: a(3), bad: a(1), ember: a(if light { 1 } else { 9 }), raised: Ink::Plain, line: a(8), plus: Ink::Plain, minus: Ink::Plain, code: [a(5), a(2), a(3), a(4), a(6), a(8)], back: if light { [255, 255, 255] } else { [12, 12, 12] }, light }
    }
    pub fn s(&self, i: Ink) -> Style {
        Style::new(i)
    }
    pub fn text(&self) -> Style {
        Style::new(self.ink)
    }
    pub fn strong(&self) -> Style {
        Style::new(self.ink).bold()
    }
    pub fn quiet(&self) -> Style {
        Style::new(self.soft)
    }
    pub fn dim(&self) -> Style {
        Style::new(self.faint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_can_be_read_on_every_terminal() {
        assert_eq!(all().len(), 28);
        let rgb = |i: Ink| match i { Ink::Rgb(r, g, b) => [r, g, b], _ => panic!("a colour") };
        for t in all() {
            for light in [false, true] {
                let l = t.look(light);
                let usual: Rgb = if light { [255, 255, 255] } else { [18, 18, 18] };
                for (what, c, least) in [("ink", l.ink, 7.0), ("accent", l.accent, 4.5), ("ok", l.ok, 4.5), ("need", l.need, 4.5), ("bad", l.bad, 4.5), ("ember", l.ember, 4.5), ("faint", l.faint, 4.0)] {
                    assert!(contrast(rgb(c), l.back) >= least - 0.01 && contrast(rgb(c), usual) >= least - 0.01, "{} {what} light={light}", t.name);
                }
                // red stays red and green stays green, or a refusal could look like a yes
                let (ok, bad) = (hue(rgb(l.ok)).0, hue(rgb(l.bad)).0);
                assert!((80.0..190.0).contains(&ok) && !(20.0..330.0).contains(&bad), "{} ok {ok} bad {bad}", t.name);
            }
        }
    }

    #[test]
    fn found_by_the_start_of_a_name() {
        assert_eq!(named("RYU").unwrap().name, "ryu");
        assert_eq!(named("velvet").unwrap().name, "velvetnight");
        assert!(named("black").is_none(), "three themes begin like that");
    }
}
