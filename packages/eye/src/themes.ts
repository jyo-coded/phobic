// The 28 themes of HANCORE (MIT licence, see NOTICE.md), and what the interface makes of them.
//
// A theme is made for a terminal. Here its colours also have to carry text and meaning, so they are moved towards the
// text colour until they can be read, and "allowed", "asks", "refused" and "refusals off" always stay green, yellow, red
// and orange: where a theme has no such colour, ours is used. test/themes.test.ts holds every theme to that.
import type { RGB } from "./eye.ts";

/** name, background, text, accent; keyword, string, number, function, type, comment; the colours of its terminal */
const TABLE = `
banish 0c0b0d d8d1cc ff2fb3 bd5cff f2f2ea 8f57ff 6c70e0 53b1ca 7d8581 ff4a78 f2f2ea 8f57ff 6c70e0 bd5cff 53b1ca ff6f93
batou 121212 dbd9d3 605d5b 7286a8 6d837e cc6528 77899a c9c6ad 626a78 e19e74 a5a297 c6c4b0 605d5b 8a8575 c2bbb0 cc6528
blackgold 0d0d0d ebdbb2 6e6a58 8f6fd6 7c7c7c d86a29 7f9080 bba84a 8a8574 d35f5f a3850e 4d574e 6e6a58 bfa75d 7a6a2c d86a29
blackmoney 0c0c0c d8d4b4 d8d4b4 689e80 2a593f d8785b d8d4b4 4e5f51 a8a385 dd5670 2a593f 525b54 d8d4b4 689e80 88c6a3 d8785b
blackturq 0a0a0a c8dcdc adf0e9 c58af5 8fecd5 ff8a4d adf0e9 ffd84a 6e8e8c d35f5f 8fecd5 a9d1d7 adf0e9 485362 5a676b ff8a4d
demon 0f0f0f eaeaea 5c624b 655e56 586259 e24c00 5c624b 7a7d80 6b6867 bb1c1c 586259 e24c00 5c624b 655e56 7a7d80 ff4500
dos-moos 131516 f8ebe3 819890 8fb87a b8ce76 e0c15c a5b5ab f4e276 72856c f0334a 819890 f4e276 a5b5ab 72856c 6d877d e0c15c
greek-noir 171717 ccd0cf f25623 f89a57 9cab76 f0913a 88a57d aeab94 878e87 aeab94 f25623 757864 88a57d f56e0f 7b837b f0913a
harbor dfe4c4 1c2d28 5e81ac 386593 4a6a4a 9d4b25 386593 8f5424 606c68 b14752 556753 dc8164 4c6c94 8a5b81 3d727d 9d4b25
harbordark 1b1b1b efebdc e75a50 9683a1 a99b7a e67e22 9ba2a6 e1ce98 817f68 f44336 e75a50 a99b7a e58980 77838a 6d6d6d e67e22
inkypinky 13131d e0dce8 7c7ca8 9f859f a6b2c7 d18ba2 7c7ca8 919ab7 434353 ea90a8 a6b2c7 d18ba2 7c7ca8 9f859f 919ab7 f0a8b0
kanso 090e13 c5c9c7 8ba4b0 a292a3 8a9a7b c4b28a 8ba4b0 8ea4a2 393b44 c4746e 8a9a7b c4b28a 8ba4b0 a292a3 8ea4a2 dca561
labra 040704 d3d7b5 e33d84 d54a8e 747f11 d3dd2c e33d84 7d7a56 585d58 ee585d 747f11 d3dd2c e33d84 d54a8e 7d7a56 f37276
lasthorizon 0c0b0c f1f1ef b59790 b19be2 468a9b ea8160 929fc8 b4a4c4 949fa6 c38b7b 87a9b0 6b5e73 b59790 c4d8e2 a5a0b6 e2c1b8
mechanoonna 1c1b19 f0e4c5 d4bd99 afa499 a89984 ebdbb2 908d88 d4bd99 6b655c c5564a a89984 ebdbb2 908d88 afa499 d4bd99 e0905c
moodpeak 181c22 e0e6ed 4ecdc4 b388eb 4ecdc4 ffb38a 6a85ff e8ffad 8791a6 ff7b92 4ecdc4 82eeff 6a85ff b388eb c9aff0 ffb38a
oxford 292b31 d6d1c9 bda07f b7a593 76856a f3e9bd bda07f 9b907f 646466 dd5544 76856a f3e9bd bda07f b7a593 9b907f f28b7c
oxocarbon 161616 f2f4f8 33b1ff 78a9ff be95ff 82cfff ff7eb6 78a9ff 525252 3ddbd9 33b1ff ee5396 42be65 be95ff ff7eb6 78a9ff
roseofdune f5e6d3 35302a 76634c 713a56 76661d 9b5625 9e4f5b 713a56 8c7458 a02b16 9e4f5b 644535 76634c 78292e 713a56 9b5625
ryu 050505 d6d0c5 525e5a c2a46d 8b9388 e07969 75897f 51605b 404040 da614e 8b9388 51605b 75897f c2a46d 717c7c e07969
saga 05080a f3ceff b2fff3 dfbaff baf7b5 ffc79b 9ab4f9 fff6c3 9094a2 ff9fbc baf7b5 fff6c3 b2fff3 dfbaff ffc79b ffc79b
sapphire 060d1f e0f7fa f7c3c6 85cec4 6488ea d5edeb f7c3c6 fff6d2 51688e e95c4b 6488ea d5edeb f7c3c6 85cec4 fff6d2 ffa69e
shadesofjade 00110b e6f6f0 d1ffb0 e25f4b 00a86b ff6600 8fc85c d1ffb0 5e8a72 ff3370 00a86b d1ffb0 ff6600 8fc85c 80d4b5 ff6600
solitude 101315 cacccc 798186 aeaeae 9fa5a9 d9dbdc 798186 707070 4b4e55 565d60 9fa5a9 d9dbdc 798186 aeaeae 707070 d87c4a
thegreek d0d0c8 242424 de6a41 624d85 3d6035 953b19 754e3e 794e17 59574d db0030 2e3125 51573b de6a41 43432b 6b1f2f 953b19
turbonite 0b0c0c eae9e3 ed9a1d 9a7a3c a7a483 c84f8a 847b4e ebd698 7f7b71 f24331 6e6a64 ed9a1d 847b4e a7a483 ebd698 c84f8a
velvetnight 0a101f ffffff 9099a5 f9cbf6 5c637a e2687c c24f40 e5af1b 9099a5 982a4b 5c637a e5af1b 9099a5 e2687c c24f40 e2687c
whitegold dedbc8 0c0c14 005c32 2e311a 005c32 6c5319 2e311a 725c0a 5a5340 4b0304 725c0a 2e311a 005c32 762b2f 3b3b3b 6c5319
`;

export type Theme = { name: string; light: boolean; bg: RGB; fg: RGB; accent: RGB; /** Keyword, string, number, function, type, comment */ code: RGB[]; rest: RGB[] };
export type Tokens = Record<"sheet" | "raised" | "lifted" | "ink" | "ink-2" | "ink-3" | "accent" | "ok" | "need" | "bad" | "ember" | "code-kw" | "code-str" | "code-num" | "code-fn" | "code-type" | "code-com", RGB>;

const rgb = (hex: string): RGB => { const n = parseInt(hex, 16); return [n >> 16, (n >> 8) & 255, n & 255]; };
const light = (c: RGB) => { const [r, g, b] = c.map((v) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)); return 0.2126 * r + 0.7152 * g + 0.0722 * b; };
export const contrast = (a: RGB, b: RGB) => { const [x, y] = [light(a), light(b)]; return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
export const mix = (a: RGB, b: RGB, t: number): RGB => [0, 1, 2].map((i) => Math.round(a[i] + (b[i] - a[i]) * t)) as unknown as RGB;
export const css = (c: RGB, alpha = 1) => `rgb(${c.join(" ")}${alpha < 1 ? ` / ${alpha}` : ""})`;

/** The colour itself, or the nearest one on the way to `to` that can be read on all of these. */
function readable(c: RGB, on: RGB[], least: number, to: RGB): RGB {
  for (let t = 0; t < 1; t += 0.04) { const x = mix(c, to, t); if (on.every((b) => contrast(x, b) >= least)) return x; }
  return to;
}
/** Hue in degrees, and how strong the colour is */
export function hue(c: RGB): [number, number] {
  const [r, g, b] = c, max = Math.max(...c), d = max - Math.min(...c);
  return [d ? ((((max === r ? (g - b) / d : max === g ? (b - r) / d + 2 : (r - g) / d + 4) * 60) % 360) + 360) % 360 : 0, max ? d / max : 0];
}
/** What has a meaning: the hue it must have (from, to, best), and ours for dark and light */
export const MEANING = { ok: [95, 176, 145, "88c6a3", "20664a"], need: [37, 62, 46, "e3b130", "7d5a00"], bad: [338, 372, 354, "e0637c", "a82644"], ember: [13, 35, 22, "e8824f", "a3441f"] } as const;

export const themes: Theme[] = TABLE.trim().split("\n").map((l) => {
  const [name, ...c] = l.split(" "), [bg, fg, accent, ...more] = c.map(rgb);
  return { name, light: light(bg) > 0.35, bg, fg, accent, code: more.slice(0, 6), rest: more.slice(6) };
});

const made = new Map<Theme, Tokens>();
export function tokens(t: Theme): Tokens {
  const had = made.get(t);
  if (had) return had;
  const white: RGB = [255, 255, 255], raised = t.light ? mix(t.bg, white, 0.34) : mix(t.bg, t.fg, 0.04), lifted = t.light ? mix(t.bg, white, 0.6) : mix(t.bg, t.fg, 0.085);
  const on = [t.bg, raised, lifted], end: RGB = t.light ? [0, 0, 0] : white, read = (c: RGB, least = 4.5) => readable(readable(c, on, least, t.fg), on, least, end);
  const meaning = (k: keyof typeof MEANING) => {
    const [from, to, best, dark, paper] = MEANING[k], far = (c: RGB) => { const h = hue(c)[0]; return Math.min(Math.abs(h - best), Math.abs(h + 360 - best)); };
    const own = [...t.rest, ...t.code, t.accent].filter((c) => { const [h, s] = hue(c); return s > 0.38 && ((h >= from && h <= to) || (h + 360 >= from && h + 360 <= to)); }).sort((a, b) => far(a) - far(b))[0];
    // towards white or black, not towards the text: its hue has to stay
    return readable(own ?? rgb(t.light ? paper : dark), on, 4.5, end);
  };
  const out: Tokens = {
    sheet: t.bg, raised, lifted, ink: readable(t.fg, on, 7, end),
    "ink-2": read(mix(t.fg, t.bg, 0.3), 5.6), "ink-3": read(mix(t.fg, t.bg, 0.55)), accent: read(t.accent),
    ok: meaning("ok"), need: meaning("need"), bad: meaning("bad"), ember: meaning("ember"),
    "code-kw": read(t.code[0]), "code-str": read(t.code[1]), "code-num": read(t.code[2]), "code-fn": read(t.code[3]), "code-type": read(t.code[4]), "code-com": read(t.code[5]),
  };
  made.set(t, out);
  return out;
}
