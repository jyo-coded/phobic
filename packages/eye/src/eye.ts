// Draws the eye of something that hunts: a heavy slanted lid, a slit for a pupil, an iris that burns. It is made of the
// text it looks at, and lit character by character. It knows nothing about the agent; mind.ts decides the pose.
//
// How it stays cheap: the text is kept as two masks (thin and bold), and one more line of it needs one more line drawn.
// For a picture, light and colour are worked out once per character; then every point gets the light of its character
// where the mask has a stroke, and a faint glow elsewhere. All of that happens in memory, and the window gets one finished
// image. Doing it with canvases laid over each other cost the graphics process three times as much.
import { ramp } from "./colours.ts";

export type Pose = {
  /** 0 closed, 0.6 at ease, 1 wide open */
  lid: number;
  /** The same without a blink that is just passing: whatever hangs on that must not flicker with it */
  open: number;
  /** Where it looks, -1…1. Right and down are positive */
  x: number;
  y: number;
  /** 0 a thin slit … 1 wide */
  pupil: number;
  /** 1: the slit is a bar, like the cursor of a terminal */
  block: number;
  /** How far the iris is green or grey instead of amber, 0…1: the state of the refusal switch */
  green: number;
  grey: number;
  /** How far its colour has gone from there to the tone of the moment, 0…1 */
  tint: number;
  /** How brightly it burns: 1 as usual */
  fire: number;
  /** Turn of the fibres in the iris, in radians */
  spin: number;
  /** 0 gone … 1 here. In between it gathers from loose characters */
  here: number;
};
export type RGB = readonly [number, number, number];
export type Spot = { x: number; y: number; r: number };
/** Height for a width */
export const tall = (width: number) => Math.round(width * 0.56);

const TEXT = 5.5; // size of the characters in CSS pixels
const IRIS = 0.43, REACH = 0.52, RISE = 0.2, BALL = 1.06; // in half widths of the eye: the iris, how far it goes to the side and up, the eyeball
const clamp = (v: number, lo = 0, hi = 1) => (v < lo ? lo : v > hi ? hi : v);
const step = (a: number, b: number, v: number) => { const t = clamp((v - a) / (b - a)); return t * t * (3 - 2 * t); };

/** Smooth random values around a circle: the fibres of the iris, the strokes of the brow. */
function fibres(n: number, seed: number) {
  const v = Float32Array.from({ length: n }, (_, i) => Math.abs(Math.sin((i + 1) * 91.7 + seed) * 43758.5) % 1);
  return (turns: number) => {
    const t = ((turns % 1) + 1) % 1 * n, i = Math.floor(t), f = t - i;
    return v[i % n] + (v[(i + 1) % n] - v[i % n]) * f * f * (3 - 2 * f);
  };
}
const coarse = fibres(31, 1.3), fine = fibres(79, 7.1), strokes = fibres(61, 3.7);

export class Eye {
  readonly canvas = document.createElement("canvas");
  readonly height: number;
  /** Centre and size of the pupil in CSS pixels, for whoever draws the line of sight */
  spot: Spot = { x: 0, y: 0, r: 0 };
  private out = this.canvas.getContext("2d", { willReadFrequently: true })!; // kept in memory: it is small, and made there
  /** One line of text, as it is drawn before it goes into the masks */
  private pen = document.createElement("canvas").getContext("2d", { willReadFrequently: true })!;
  private masks: [Uint8Array, Uint8Array];
  private image: ImageData;
  private cols: number;
  private rows: number;
  private cw: number;
  private ch: number;
  /** For each character: red, green, blue, strength (all 0 to 255), and whether it is bold */
  private cells: Float32Array;
  private bold: Uint8Array;
  private grain: Float32Array;
  /** For each column of points: the character it belongs to, and the two it lies between with the part of the second */
  private over: Uint16Array;
  private near: Uint16Array;
  private part: Float32Array;
  /** For each line of characters: the first and the last that is lit */
  private from: Int16Array;
  private to: Int16Array;
  private source = "·";
  private fresh = "";
  private next = 0;
  private last = "";
  /** Amber, green, grey, and the mixture of them that is shown */
  private irises: Float32Array[];
  private ramp: Float32Array;
  private mixed = [0, 0];
  private fonts: string[];

  constructor(readonly width: number, font: string, private ink: RGB, private dark: boolean) {
    this.height = tall(width);
    const dpr = Math.min(devicePixelRatio || 1, 2), [w, h] = [Math.round(width * dpr), Math.round(this.height * dpr)];
    [this.canvas.width, this.canvas.height] = [w, h];
    this.canvas.style.cssText = `width:${width}px;height:${this.height}px`;
    this.ch = Math.round(TEXT * 1.04 * dpr); // whole points: the text moves up by copying
    this.rows = Math.ceil(h / this.ch);
    [this.pen.canvas.width, this.pen.canvas.height] = [w, this.ch];
    this.fonts = [400, 700].map((weight) => `${weight} ${(TEXT * dpr).toFixed(2)}px ${font}`);
    this.pen.font = this.fonts[0];
    this.cw = this.pen.measureText("0".repeat(100)).width / 100;
    this.cols = Math.ceil(w / this.cw);
    this.masks = [new Uint8Array(w * this.rows * this.ch), new Uint8Array(w * this.rows * this.ch)];
    this.image = new ImageData(w, h);
    const n = this.cols * this.rows;
    this.cells = new Float32Array(n * 4);
    this.bold = new Uint8Array(n);
    const between = (x: number) => Math.max(0, (x + 0.5) / this.cw - 0.5);
    this.over = Uint16Array.from({ length: w }, (_, x) => Math.min(this.cols - 1, Math.floor((x + 0.5) / this.cw)));
    this.near = Uint16Array.from({ length: w }, (_, x) => Math.min(this.cols - 1, Math.floor(between(x))) * 4);
    this.part = Float32Array.from({ length: w }, (_, x) => between(x) % 1);
    [this.from, this.to] = [new Int16Array(this.rows), new Int16Array(this.rows)];
    this.grain = Float32Array.from({ length: n }, (_, i) => Math.abs(Math.sin(i * 12.9898 + 4.1) * 43758.5453) % 1);
    this.irises = [ramp("amber", dark), ramp("green", dark), ramp("grey", dark)];
    this.ramp = this.irises[0].slice();
  }

  /** The iris between its colours, only mixed anew while it changes */
  private blend(green: number, grey: number) {
    if (green === this.mixed[0] && grey === this.mixed[1]) return;
    this.mixed = [green, grey];
    const [a, b, c] = this.irises;
    for (let i = 0; i < this.ramp.length; i++) this.ramp[i] = a[i] * (1 - green - grey) + b[i] * green + c[i] * grey;
  }

  /** The text it is made of, over and over. `fill`: shows it at once, instead of letting it rise in line by line. */
  feed(text: string, fill = false) {
    this.source = text.replace(/\s+/g, "") || "·"; // gaps between words would tear holes into the outline
    [this.fresh, this.next] = ["", 0];
    if (fill) for (let i = 0; i < this.rows; i++) this.rise();
  }
  /** More text, just written: it comes in next, before the older one goes round again. */
  push(text: string) { this.fresh = (this.fresh + text.replace(/\s+/g, "")).slice(-40 * this.cols); }
  /** How many lines of that are waiting below */
  get waiting() { return Math.floor(this.fresh.length / this.cols); }

  /** Everything moves up by one line, and the next one comes in from below. */
  rise() {
    const { cols, rows, ch } = this;
    let line = "";
    if (this.waiting) {
      [line, this.fresh] = [this.fresh.slice(0, cols), this.fresh.slice(cols)];
      this.source = (this.source + line).slice(-4000);
      this.next = 0;
    } else while (line.length < cols) { const part = this.source.slice(this.next, this.next + cols - line.length); line += part; this.next = this.next + part.length >= this.source.length ? 0 : this.next + part.length; }
    const { pen, masks } = this, w = pen.canvas.width;
    for (const k of [0, 1]) {
      pen.clearRect(0, 0, w, ch);
      pen.font = this.fonts[k];
      pen.fillText(line, 0, 0.8 * ch);
      const drawn = pen.getImageData(0, 0, w, ch).data, mask = masks[k], at = w * (rows - 1) * ch;
      mask.copyWithin(0, w * ch);
      for (let i = 0; i < w * ch; i++) mask[at + i] = Math.min(255, drawn[i * 4 + 3] * 1.3); // so small, strokes need to be a little stronger
    }
    this.last = "";
  }

  /** `frame`: how visible the frame around the pupil is. `thread`: where a line from it leaves the picture, to the readout */
  draw(p: Pose, tone: RGB, frame = 0, thread: readonly [number, number] | null = null) {
    const now = `${Object.values(p).map((v) => Math.round(v * 150))},${tone.map((v) => v >> 2)},${frame},${thread}`;
    if (now === this.last) return; // less than half a pixel: nothing anyone could see
    this.last = now;
    this.blend(p.green, p.grey);
    const { cols, rows, cw, ch, ink, dark, grain, ramp, cells, bold, from, to } = this;
    const w = this.canvas.width, h = this.canvas.height, dpr = w / this.width, a = w * 0.452, cx = w * 0.505, cy = h * 0.565;
    const slim = 0.07 + 0.3 * p.pupil, sh = 0.8 + 0.06 * p.pupil; // the slit, in radii of the iris
    // the lids go with it: wider when it looks up, lower when it looks down
    const wide = (lid: number) => clamp(lid * (1 + 0.75 * Math.max(0, -p.y) - 0.16 * Math.max(0, p.y)), 0, 1.15), lid = wide(p.lid), open = wide(p.open), edge = ch * 0.72;
    /** The lids at u, -1 at the corner by the nose … 1 at the outer one, which sits higher */
    const line = (u: number) => 0.02 - 0.17 * u, bow = (u: number) => Math.max(0, 1 - u * u);
    const upper = (u: number, l = lid) => { const k = bow(u); return line(u) + 0.05 * k - (0.56 * k ** (0.7 + 0.16 * u) * (1 + 0.3 * u) * (1 - 0.18 * k) + 0.05 * k) * l; };
    const lower = (u: number, l = lid) => { const k = bow(u); return line(u) + 0.05 * k + (0.4 * k ** 1.05 * (1 + 0.1 * u) - 0.05 * k) * Math.min(1.08, 0.2 + l * 1.25) * Math.min(1, l * 5); };

    // Where it looks, along the slant from corner to corner, and never so far that the pupil goes under a lid: you can
    // always see what it looks at. Only a blink passes over it. The eyeball looks along g; i and j span the iris, seen from there
    const u0 = clamp(p.x, -1, 1) * REACH, above = upper(u0, open) + 0.17 * Math.min(1, open * 2), under = lower(u0, open) - 0.15, v0 = above < under ? clamp(0.7 * line(u0) + clamp(p.y, -1, 1) * RISE, above, under) : (above + under) / 2;
    const gx = u0 / BALL, gy = v0 / BALL, gz = Math.sqrt(1 - gx * gx - gy * gy), n = Math.hypot(gx, gz), ix = gz / n, iz = -gx / n, jx = gy * iz, jy = n, jz = -gy * ix, px0 = cx + u0 * a, py0 = cy + v0 * a;

    cells.fill(0);
    from.fill(cols);
    to.fill(-1);
    for (let c = 0; c < cols; c++) {
      const x = (c + 0.5) * cw - cx, u = x / a;
      if (u < -1 || u > 1) continue;
      const t = cy + upper(u) * a, b = cy + lower(u) * a, wing = Math.sqrt(bow(u));
      for (let r = 0; r < rows; r++) {
        const y = (r + 0.5) * ch, i = r * cols + c;
        let v = 0, red = ink[0], green = ink[1], blue = ink[2];
        if (y > t && y < b) {
          // under the lids: hardly any white, deep in the shadow of the brow
          const depth = (y - t) / a, shade = 0.16 + 0.84 * step(0, 0.2, depth), nx = x / (a * BALL), ny = (y - cy) / (a * BALL), nz = Math.sqrt(Math.max(0, 1 - nx * nx - ny * ny));
          v = (0.07 + 0.11 * nz * nz) * shade * (0.35 + 0.65 * wing);
          if (nx * gx + ny * gy + nz * gz > 0) {
            const px = ((nx * ix + nz * iz) * BALL) / IRIS, py = ((nx * jx + ny * jy + nz * jz) * BALL) / IRIS, d = Math.hypot(px, py);
            if (d < 1) {
              // how far this is outside of the slit; the fibres run away from it, not from a point
              const along = clamp(Math.abs(py) / sh), side = slim * (1 - along * along) ** (0.9 - 0.65 * p.block), out = Math.abs(px) - side;
              const rr = clamp(along >= 1 ? (d - sh) / (1 - sh) : out / Math.max(0.12, Math.sqrt(Math.max(0, 1 - py * py)) - side));
              if (out < 0 && along < 1) v = dark ? 0 : 1; // on paper the pupil is ink, not a gap
              else {
                const turns = Math.atan2(py, px * 1.3) / (Math.PI * 2) + p.spin / (Math.PI * 2), rim = step(0.8, 0.95, d);
                const ray = 0.7 * coarse(turns + rr * 0.012) + 0.3 * fine(turns - rr * 0.02), glow = Math.max(0, px * 0.55 + py * 0.8);
                v = (0.24 + 1.2 * ray * ray * ray + 0.7 * Math.exp(-rr * 5.5) + 0.6 * glow * glow) * (1 - 0.94 * rim) * (0.2 + 0.8 * shade) * p.fire;
                const k = clamp(Math.round((rr * 0.8 + (1 - ray) * 0.32) * 64), 0, 64) * 3, m = p.tint * 0.86, bright = 1.2 - 0.62 * rr;
                red = ramp[k] + (Math.min(255, tone[0] * bright) - ramp[k]) * m;
                green = ramp[k + 1] + (Math.min(255, tone[1] * bright) - ramp[k + 1]) * m;
                blue = ramp[k + 2] + (Math.min(255, tone[2] * bright) - ramp[k + 2]) * m;
                // a window reflected in it: a few characters that catch the light, strongest in the middle
                const shine = Math.max(0, 1 - Math.hypot((px + 0.43) / 0.27, (py + 0.2) / 0.17) ** 2) ** 0.5 * Math.min(1, depth / 0.05);
                if (shine > 0.1) {
                  v = dark ? Math.max(v, 0.42 + 0.46 * shine) : v * (1 - shine); // on paper light is what stays empty
                  const w = 0.92 * shine;
                  [red, green, blue] = [red + (ink[0] - red) * w, green + (ink[1] - green) * w, blue + (ink[2] - blue) * w];
                }
              }
            }
          }
        } else if (y <= t) {
          // the brow presses down towards the nose: a ridge, and coarse strokes that fan out above it
          const up = (t - y) / a, ridge = 0.1 + 0.055 * (u + 1), reach = ridge + 0.2 * (1 - 0.25 * u);
          v = (0.62 - 0.2 * u) * wing ** 0.5 * Math.max(0, 1 - Math.abs(up - ridge) / (0.045 - 0.012 * u));
          if (up > ridge && up < reach) v = Math.max(v, 1.15 * Math.max(0, strokes(u * 0.36 + up * 0.55) - 0.4) * (1 - (up - ridge) / (reach - ridge)) * wing);
        } else {
          const down = (y - b) / a;
          if (down < 0.2) v = 0.75 * Math.max(0, strokes(0.3 + u * 0.36 - down * 0.8) - 0.45) * (1 - down / 0.2) * wing;
        }
        // the edges of the lids are wet: the upper one is the brightest line of all
        v = Math.max(v, (1 - Math.abs(y - t) / edge) * (0.5 + 0.45 * wing), (1 - Math.abs(y - b) / edge) * 0.6 * (0.4 + 0.6 * wing));
        v *= clamp((p.here * 1.3 - grain[i]) / 0.3);
        if (v < 0.035) continue;
        bold[i] = v > 0.5 ? 1 : 0;
        cells[i * 4] = red; cells[i * 4 + 1] = green; cells[i * 4 + 2] = blue; cells[i * 4 + 3] = clamp(v) ** 1.05 * 255;
        if (c < from[r]) from[r] = c;
        if (c > to[r]) to[r] = c;
      }
    }

    this.compose();

    const g = this.out, r = IRIS * a;
    let shape: Path2D | null = null;
    if (p.lid > 0.06 && p.here > 0.5) { // its colour glows behind all of it
      shape = new Path2D();
      for (let k = 0; k <= 40; k++) { const u = k / 20 - 1; shape.lineTo(cx + u * a, cy + upper(u) * a); }
      for (let k = 40; k >= 0; k--) { const u = k / 20 - 1; shape.lineTo(cx + u * a, cy + lower(u) * a); }
      shape.closePath();
      const core = [0, 1, 2].map((c) => Math.round(ramp[24 + c] + (tone[c] - ramp[24 + c]) * p.tint)).join(" "), q = g.createRadialGradient(px0, py0, r * 0.1, px0, py0, r * 1.25);
      q.addColorStop(0, `rgb(${core} / ${(0.16 * p.fire).toFixed(3)})`);
      q.addColorStop(1, `rgb(${core} / 0)`);
      g.save(); g.clip(shape); g.globalCompositeOperation = "destination-over"; g.fillStyle = q; g.fillRect(0, 0, w, h); g.restore();
    }
    if (shape) { // characters have corners, a slit has none: it is cut out along its exact edge
      const slit = new Path2D(), sx = r * ix, sy = r * jy;
      for (let k = 0; k <= 48; k++) { const q = k < 24 ? 1 - k / 12 : (k - 24) / 12 - 1, half = slim * (1 - q * q) ** (0.9 - 0.65 * p.block) * (k < 24 ? 1 : -1); slit.lineTo(px0 + half * sx, py0 + q * sh * sy); }
      slit.closePath();
      g.save(); g.clip(shape);
      if (dark) { g.globalCompositeOperation = "destination-out"; g.fill(slit); g.globalCompositeOperation = "source-over"; } else { g.fillStyle = `rgb(${ink.join(" ")} / 0.9)`; g.fill(slit); }
      g.restore();
    }
    if (p.here > 0.5) { // the edges of the lids, drawn as blades: thin at the corners, with a hook at the inner one
      const blade = (f: (u: number) => number, thick: number, alpha: number) => {
        g.beginPath();
        for (let k = 0; k <= 40; k++) { const u = k / 20 - 1; g.lineTo(cx + u * a, cy + f(u) * a); }
        for (let k = 40; k >= 0; k--) { const u = k / 20 - 1; g.lineTo(cx + u * a, cy + (f(u) - thick * bow(u) ** 0.5 * (1.2 - 0.3 * u)) * a); }
        g.fillStyle = `rgb(${ink.join(" ")} / ${(alpha * p.here).toFixed(3)})`;
        g.fill();
      };
      blade(upper, 0.034, 0.85);
      blade((u) => upper(u) - (0.1 + 0.055 * (u + 1)) * bow(u) ** 0.2, 0.014, 0.3);
      blade(lower, -0.012, 0.5);
      g.beginPath(); g.moveTo(cx - a, cy + line(-1) * a); g.lineTo(cx - a * 1.1, cy + (line(-1) + 0.13) * a); g.lineTo(cx - a * 0.965, cy + lower(-0.965) * a); g.fill();
    }
    const half = Math.round((slim * 0.55 + 0.34) * r);
    this.spot = { x: px0 / dpr, y: py0 / dpr, r: half / dpr };
    if (frame > 0.02 && p.lid > 0.3) {
      g.strokeStyle = `rgb(${ink.join(" ")} / ${(0.7 * frame * step(0.3, 0.5, p.lid)).toFixed(3)})`;
      g.lineWidth = Math.max(1, Math.round(dpr * 0.75));
      g.strokeRect(Math.round(px0 - half) + 0.5, Math.round(py0 - half) + 0.5, half * 2, half * 2);
      if (thread) {
        const tx = thread[0] * dpr - px0, ty = thread[1] * dpr - py0, k = half / Math.max(Math.abs(tx), Math.abs(ty), 1);
        g.globalAlpha = 0.5;
        g.beginPath(); g.moveTo(px0 + tx * k, py0 + ty * k); g.lineTo(px0 + tx, py0 + ty); g.stroke();
        g.globalAlpha = 1;
      }
    }
  }

  /** Puts the image together: strokes of characters, and between them the same light once more, soft and faint, like the
      glow of an old screen. Runs for every point of every picture, so everything that can be known before is in a table. */
  private compose() {
    const { cells, bold, masks: [thin, thick], cols, rows, ch, cw, image, near, part, over, from, to } = this, out = image.data, w = image.width, h = image.height, faint = (this.dark ? 0.34 : 0.24) / 255;
    const row = new Float32Array((cols + 2) * 4); // the light between two lines of characters: red, green, blue, each times the strength, and the strength
    out.fill(0);
    for (let y = 0; y < h; y++) {
      const r = Math.min(rows - 1, (y / ch) | 0), q = Math.max(0, (y + 0.5) / ch - 0.5), r0 = Math.min(rows - 1, q | 0), r1 = Math.min(rows - 1, r0 + 1), f = q - r0;
      const first = Math.max(0, Math.min(from[r0], from[r1]) - 1), last = Math.min(cols, Math.max(to[r0], to[r1]) + 2);
      if (first >= last) continue;
      for (let c = first, k = first * 4; c <= last; c++, k += 4) {
        const i = (r0 * cols + c) * 4, j = (r1 * cols + c) * 4, a = c < cols ? cells[i + 3] * (1 - f) : 0, b = c < cols ? cells[j + 3] * f : 0;
        row[k] = a ? cells[i] * a : 0; row[k + 1] = a ? cells[i + 1] * a : 0; row[k + 2] = a ? cells[i + 2] * a : 0;
        if (b) { row[k] += cells[j] * b; row[k + 1] += cells[j + 1] * b; row[k + 2] += cells[j + 2] * b; }
        row[k + 3] = a + b;
      }
      for (let x = (first * cw) | 0, end = Math.min(w, Math.ceil(last * cw)), line = y * w, o = (line + x) * 4; x < end; x++, o += 4) {
        const k = near[x], g = part[x], e = 1 - g, i = r * cols + over[x], stroke = (cells[i * 4 + 3] * (bold[i] ? thick : thin)[line + x]) / 65025, rest = faint * (1 - stroke), alpha = stroke + (row[k + 3] * e + row[k + 7] * g) * rest;
        if (alpha < 0.004) continue;
        const u = rest / alpha, s = stroke / alpha;
        out[o] = cells[i * 4] * s + (row[k] * e + row[k + 4] * g) * u;
        out[o + 1] = cells[i * 4 + 1] * s + (row[k + 1] * e + row[k + 5] * g) * u;
        out[o + 2] = cells[i * 4 + 2] * s + (row[k + 2] * e + row[k + 6] * g) * u;
        out[o + 3] = alpha * 255;
      }
      row.fill(0, first * 4, (last + 1) * 4);
    }
    this.out.putImageData(image, 0, 0);
  }
}
