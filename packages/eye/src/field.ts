// A sheet of loose characters behind the text of a message box. They lie there so faintly that you hardly see them, light
// up and sway around the pointer or a finger, and come to rest again. Nothing is drawn while nothing moves.
import { css, mix } from "./themes.ts";
import type { RGB } from "./eye.ts";
import { next } from "./pace.ts";

/** The characters, their cells, and how far the light reaches: most of it, and all of it */
const SIGNS = "·+×/\\<>=~:;-|*·°^_·", W = 12.5, H = 16, REACH = 78, FAR = 135;

export type Look = { ink: RGB; accent: RGB; font: string; still: boolean; dark: boolean };

export class Field {
  private g = document.createElement("canvas").getContext("2d", { willReadFrequently: true })!; // small: cheaper without the graphics processor
  private at = { x: -999, y: -999 };
  private was = { x: -999, y: -999 };
  private ring: { x: number; y: number; t: number } | null = null;
  private power = 0;
  private want = 0;
  private last = 0;
  private drawn = 0;
  private colours: string[] = [];
  private size: ResizeObserver;
  private gone = new AbortController();
  private signs: { x: number; y: number; s: string; a: number; calm: number }[] = [];
  private box: HTMLElement;

  constructor(private el: HTMLElement, private look: Look) {
    this.box = el.parentElement!;
    el.append(this.g.canvas);
    this.size = new ResizeObserver(() => this.lay());
    this.size.observe(el);
    const on = { signal: this.gone.signal, passive: true };
    let r = el.getBoundingClientRect(), seen = 0;
    const feel = (e: PointerEvent, press: boolean) => {
      if (e.timeStamp - seen > 250) [r, seen] = [el.getBoundingClientRect(), e.timeStamp]; // it hardly ever moves
      const x = e.clientX - r.x, y = e.clientY - r.y, near = x > -40 && y > -40 && x < r.width + 40 && y < r.height + 40;
      this.want = near ? 1 : 0;
      if (near) this.at = { x, y };
      if (near && press) this.ring = { x, y, t: performance.now() };
      if (near || this.power > 0.02) this.wake();
    };
    addEventListener("pointermove", (e) => feel(e, false), on);
    addEventListener("pointerdown", (e) => feel(e, true), on);
    for (const t of ["pointerup", "pointercancel"] as const) addEventListener(t, (e) => { if (e.pointerType === "touch") { this.want = 0; this.wake(); } }, on);
    document.documentElement.addEventListener("pointerleave", () => { this.want = 0; this.wake(); }, on);
    this.box.addEventListener("input", () => this.draw(0, true), on); // fainter behind your own words
  }

  set(look: Look) { this.look = look; this.lay(); }
  stop() { this.gone.abort(); this.size.disconnect(); this.look = { ...this.look, still: true }; this.g.canvas.remove(); }

  private lay() {
    const { width: w, height: h } = this.el.getBoundingClientRect(), dpr = Math.min(devicePixelRatio || 1, 2), c = this.g.canvas;
    if (!w || !h) return;
    [c.width, c.height] = [Math.round(w * dpr), Math.round(h * dpr)];
    c.style.cssText = `display:block;width:${w}px;height:${h}px`;
    this.g.setTransform(dpr, 0, 0, dpr, 0, 0);
    this.colours = [0, 1, 2, 3, 4].map((i) => css(mix(this.look.ink, this.look.accent, i / 4)));
    this.signs = [];
    for (let r = 0; r * H < h; r++) for (let k = 0; k * W < w; k++) {
      const n = Math.abs(Math.sin((r * 131 + k) * 12.9898 + r) * 43758.5453) % 1, calm = (r + 0.5) * H > h - 46 ? 0.55 : 1; // fainter behind the buttons
      if (n > 0.14) this.signs.push({ x: (k + 0.5) * W, y: (r + 0.5) * H, s: SIGNS[Math.floor(n * 997) % SIGNS.length], a: calm * (0.5 + 0.5 * ((n * 31) % 1)), calm });
    }
    this.draw(0, true);
  }
  private wake() { if (!this.look.still && !document.hidden) next(this, (t) => this.tick(t)); }
  private tick(t: number) {
    if (this.look.still) return;
    const dt = this.last ? Math.min(60, t - this.last) : 14, ringing = !!this.ring;
    this.last = t;
    // it stays lit while the pointer moves, and fades when it rests
    this.power += (this.want - this.power) * (1 - Math.exp(-dt / (this.want > this.power ? 90 : 420)));
    this.want = Math.max(0, this.want - dt / 900);
    if (this.ring && t - this.ring.t > 900) this.ring = null;
    const moving = this.power > 0.015 || this.want > 0.02 || !!this.ring;
    if (!moving) this.power = this.last = 0;
    // a soft light that moves slowly looks the same with half as many pictures
    if (!moving || ringing || t - this.drawn > 25 || Math.hypot(this.at.x - this.was.x, this.at.y - this.was.y) > 5) this.draw(t, ringing);
    if (moving) this.wake();
  }
  /** Draws what can have changed: the surroundings of the pointer, now and a moment ago, or everything. */
  private draw(t: number, everything: boolean) {
    const { g, at, was, ring, power, colours } = this, { font, dark } = this.look, c = g.canvas, quiet = this.box.querySelector("textarea")?.value ? 0.45 : 1, base = (dark ? 0.1 : 0.13) * quiet;
    const [x0, x1] = everything ? [0, c.width] : [Math.min(at.x, was.x) - FAR, Math.max(at.x, was.x) + FAR];
    [this.was, this.drawn] = [at, t];
    g.clearRect(x0, 0, x1 - x0, c.height);
    g.save();
    if (!everything) { g.beginPath(); g.rect(x0, 0, x1 - x0, c.height); g.clip(); }
    g.font = `400 11px ${font}`;
    g.textAlign = "center";
    g.textBaseline = "middle";
    let colour = -1;
    for (const s of this.signs) {
      if (s.x < x0 - W || s.x > x1 + W) continue;
      let lit = 0, sway = 0;
      if (power > 0.01) { const d = Math.hypot(s.x - at.x, s.y - at.y); if (d < FAR) { lit = Math.exp(-((d / REACH) ** 2)) * power; sway = Math.sin(d * 0.085 - t * 0.0065) * lit; } }
      if (ring) { const age = (t - ring.t) / 900, d = Math.hypot(s.x - ring.x, s.y - ring.y) - age * 230; if (Math.abs(d) < 60) lit = Math.max(lit, Math.exp(-((d / 24) ** 2)) * (1 - age) * 0.9); }
      const k = Math.round(Math.min(1, lit * 1.15) * 4);
      if (k !== colour) g.fillStyle = colours[(colour = k)];
      g.globalAlpha = Math.min(1, base * s.a + lit * s.calm * (0.52 + 0.2 * sway) * (0.55 + 0.45 * quiet));
      g.fillText(s.s, s.x + sway * 1.2, s.y + sway * 2.6);
    }
    g.restore();
  }
}
