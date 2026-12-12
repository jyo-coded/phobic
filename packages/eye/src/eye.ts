// Draws the eye: an eyeball between two lids, lit per character cell and made of the text it is looking at.
// It knows nothing about the agent; mind.ts decides the pose.
//
// How it stays cheap: the text is drawn once into two layers (thin and bold). A frame only fills two tiny pictures, one
// pixel per character, with light and colour, and lets them shine through the layers: a few image copies instead of
// hundreds of text draws.

export type Pose = {
  /** 0 closed, 1 open, a little more when wide awake */
  lid: number;
  /** Where it looks, -1…1. Right and down are positive */
  x: number;
  y: number;
  /** 0 narrow … 1 wide */
  pupil: number;
  /** 0: round, 1: a block, like the cursor of a terminal */
  block: number;
  /** How strongly the iris shows its colour, 0…1 */
  tint: number;
  /** Turn of the iris, in radians */
  spin: number;
  /** 0 gone … 1 here. In between it gathers from loose characters */
  here: number;
};
export type RGB = readonly [number, number, number];
export type Spot = { x: number; y: number; r: number };

const TEXT = 5.5; // size of the characters in CSS pixels
const [R, IRIS, YAW, PITCH] = [1.06, 0.37, 0.42, 0.25]; // in half widths of the eye, and radians
const clamp = (v: number, lo = 0, hi = 1) => (v < lo ? lo : v > hi ? hi : v);
const step = (a: number, b: number, v: number) => { const t = clamp((v - a) / (b - a)); return t * t * (3 - 2 * t); };

/** Smooth random values around a circle: the fibres of the iris. */
function fibres(n: number, seed: number) {
  const v = Float32Array.from({ length: n }, (_, i) => Math.abs(Math.sin((i + 1) * 91.7 + seed) * 43758.5) % 1);
  return (angle: number) => {
    const t = ((angle / (Math.PI * 2)) % 1 + 1) % 1 * n, i = Math.floor(t), f = t - i;
    return v[i % n] + (v[(i + 1) % n] - v[i % n]) * f * f * (3 - 2 * f);
  };
}
const [coarse, fine] = [fibres(34, 1.3), fibres(83, 7.1)];

const layer = (w: number, h: number) => {
  const c = document.createElement("canvas");
  [c.width, c.height] = [w, h];
  return c.getContext("2d")!;
};

export class Eye {
  readonly canvas = document.createElement("canvas");
  /** Centre and size of the pupil in CSS pixels, for whoever draws the line of sight */
  spot: Spot = { x: 0, y: 0, r: 0 };
  private out = this.canvas.getContext("2d")!;
  private text: [CanvasRenderingContext2D, CanvasRenderingContext2D];
  private light: [CanvasRenderingContext2D, CanvasRenderingContext2D];
  private pixels: [ImageData, ImageData];
  private mix: CanvasRenderingContext2D;
  private cols: number;
  private rows: number;
  private cell: [number, number];
  private grain: Float32Array;
  private top: Float32Array;
  private bottom: Float32Array;
  private last = "";

  constructor(readonly width: number, readonly height: number, private font: string, private ink: RGB, private dark: boolean) {
    const dpr = Math.min(devicePixelRatio || 1, 2), [w, h] = [Math.round(width * dpr), Math.round(height * dpr)];
    [this.canvas.width, this.canvas.height] = [w, h];
    this.canvas.style.cssText = `width:${width}px;height:${height}px`;
    this.out.font = `400 ${TEXT * dpr}px ${font}`;
    this.cell = [this.out.measureText("0".repeat(100)).width / 100, TEXT * 1.04 * dpr];
    [this.cols, this.rows] = [Math.ceil(w / this.cell[0]), Math.ceil(h / this.cell[1])];
    this.text = [layer(w, h), layer(w, h)];
    this.mix = layer(w, h);
    this.mix.imageSmoothingEnabled = false;
    this.light = [layer(this.cols, this.rows), layer(this.cols, this.rows)];
    this.pixels = [new ImageData(this.cols, this.rows), new ImageData(this.cols, this.rows)];
    this.grain = Float32Array.from({ length: this.cols * this.rows }, (_, i) => Math.abs(Math.sin(i * 12.9898 + 4.1) * 43758.5453) % 1);
    this.top = new Float32Array(this.cols);
    this.bottom = new Float32Array(this.cols);
  }

  /** The text the eye is made of; `from` is the first line shown, so that it can run through. */
  write(text: string, from = 0) {
    const t = text.replace(/\s+/g, "") || "·", [cw, ch] = this.cell; // gaps between words would tear holes into the outline
    this.last = "";
    this.text.forEach((g, bold) => {
      g.clearRect(0, 0, g.canvas.width, g.canvas.height);
      g.font = `${bold ? 600 : 400} ${(ch / 1.04).toFixed(2)}px ${this.font}`;
      g.fillStyle = "#fff";
      for (let r = 0; r < this.rows; r++) {
        let line = "";
        for (let at = ((r + from) * this.cols) % t.length; line.length < this.cols; at = 0) line += t.slice(at, at + this.cols - line.length);
        g.fillText(line, 0, (r + 0.8) * ch, cw * this.cols + cw);
      }
    });
  }

  /** `frame`: how visible the frame around the pupil is; `thread`: a line from it down to the caption */
  draw(p: Pose, tone: RGB, frame = 0, thread = false) {
    const now = [...Object.values(p).map((v) => Math.round(v * 400)), ...tone.map(Math.round), frame, thread].join();
    if (now === this.last) return; // nothing anyone could see
    this.last = now;
    const { cols, rows, ink, dark, grain, top, bottom } = this, [cw, ch] = this.cell;
    const [w, h] = [this.canvas.width, this.canvas.height], a = w * 0.455, cx = w / 2, cy = h * 0.53, edge = ch * 0.75;
    // the eyeball looks along g; i and j span the iris, seen from where it looks
    const [yaw, pitch] = [p.x * YAW, p.y * PITCH], gx = Math.sin(yaw) * Math.cos(pitch), gy = Math.sin(pitch), gz = Math.cos(yaw) * Math.cos(pitch);
    const n = Math.hypot(gx, gz), [ix, iz] = [gz / n, -gx / n], [jx, jy, jz] = [gy * iz, n, -gy * ix];
    const ball = R * a, size = IRIS / R, rp = 0.2 + 0.36 * p.pupil, [pw, ph] = [rp * (1 - 0.34 * p.block), rp * (1 + 0.16 * p.block)], bend = 2 + 4 * p.block;
    const lid = clamp(p.lid, 0, 1.25), low = Math.min(1, lid * 1.7);

    for (let c = 0; c < cols; c++) {
      const u = ((c + 0.5) * cw - cx) / a, s = 1 - u * u;
      if (s <= 0) { top[c] = bottom[c] = NaN; continue; }
      // the upper lid peaks towards the nose, the lower one sinks away from it, and the outer corner sits higher
      const tilt = -0.05 * a * u, up = (1 - (u + 0.15 * s) ** 2) ** 0.7, lo = (1 - (u - 0.13 * s) ** 2) ** 0.95, shut = tilt + 0.17 * a * lo;
      top[c] = cy + shut + (tilt - 0.49 * a * up - shut) * lid;
      bottom[c] = cy + shut + (tilt + 0.35 * a * lo - shut) * low;
    }

    const [thin, bold] = this.pixels.map((d) => new Uint32Array(d.data.buffer));
    thin.fill(0);
    bold.fill(0);
    for (let r = 0, i = 0; r < rows; r++)
      for (let c = 0; c < cols; c++, i++) {
        const t = top[c], b = bottom[c];
        if (t !== t) continue;
        const x = (c + 0.5) * cw - cx, y = (r + 0.5) * ch, u = x / a, wing = Math.sqrt(1 - u * u);
        let v = 0, colour = 0;
        if (y > t && y < b) {
          // under the lids: a lit ball, darker in the corners and in the shadow of the upper lid
          const nx = x / ball, ny = (y - cy) / ball, nz = Math.sqrt(Math.max(0, 1 - nx * nx - ny * ny)), shadow = 0.3 + 0.7 * step(0, 0.26 * a, y - t);
          v = (0.13 + 0.17 * nz * nz) * shadow * (0.5 + 0.5 * wing);
          if (nx * gx + ny * gy + nz * gz > 0) {
            const px = (nx * ix + nz * iz) / size, py = (nx * jx + ny * jy + nz * jz) / size, d = Math.hypot(px, py);
            if (d < 1) {
              const hole = Math.abs(px / pw) ** bend + Math.abs(py / ph) ** bend;
              if (hole < 1) v = dark ? 0 : 1; // on paper the pupil is ink, not a gap
              else {
                const angle = Math.atan2(py, px) + p.spin, rim = step(0.76, 1, d), glow = Math.max(0, px * 0.42 + py * 0.8);
                v = (0.4 + 0.3 * coarse(angle + d * 0.14) + 0.2 * fine(angle - d * 0.2) + 0.45 * glow * glow) * (1 - 0.94 * rim) * (0.4 + 0.6 * shadow);
                if (hole < 1.6) v = Math.max(v, 0.9 * (0.55 + 0.45 * shadow));
                if (!dark) v *= 0.55;
                colour = p.tint * (1 - 0.6 * rim);
              }
              // a window reflected in the eye
              if (Math.abs(px + 0.4) < 0.15 && Math.abs(py + 0.42) < 0.12 && shadow > 0.45) [v, colour] = [dark ? 1 : 0, 0];
            }
          }
        } else if (y <= t && u > -0.92 && u < 0.94) {
          // the fold above the lid, and lashes towards the outer corner
          const up = t - y, fold = a * (0.1 + 0.05 * lid);
          v = Math.max(0.3 * wing * Math.max(0, 1 - Math.abs(up - fold) / edge), up < ch * 1.9 ? 0.34 * grain[c * 7 % grain.length] * step(-0.5, 0.8, u) * lid : 0);
        }
        v = Math.max(v, (1 - Math.abs(y - t) / edge) * (0.45 + 0.55 * wing), (1 - Math.abs(y - b) / edge) * 0.5 * (0.35 + 0.65 * wing));
        v *= clamp((p.here * 1.3 - grain[i]) / 0.3);
        if (v < 0.03) continue;
        const alpha = clamp(v) ** 1.1 * 255, k = colour;
        (v > 0.56 ? bold : thin)[i] = (alpha << 24) | ((ink[2] + (tone[2] - ink[2]) * k) << 16) | ((ink[1] + (tone[1] - ink[1]) * k) << 8) | (ink[0] + (tone[0] - ink[0]) * k);
      }

    const g = this.out, m = this.mix;
    g.clearRect(0, 0, w, h);
    this.pixels.forEach((d, k) => {
      this.light[k].putImageData(d, 0, 0);
      m.globalCompositeOperation = "copy";
      m.drawImage(this.light[k].canvas, 0, 0, cols * cw, rows * ch);
      m.globalCompositeOperation = "destination-in";
      m.drawImage(this.text[k].canvas, 0, 0);
      g.drawImage(m.canvas, 0, 0);
    });
    const dpr = w / this.width, [x, y, half] = [cx + gx * ball, cy + gy * ball, Math.round(rp * IRIS * a * 1.12 + 3 * dpr)];
    this.spot = { x: x / dpr, y: y / dpr, r: half / dpr };
    if (frame > 0.02 && p.lid > 0.5) {
      g.strokeStyle = `rgb(${ink.join(" ")} / ${(0.6 * frame * step(0.5, 0.8, p.lid)).toFixed(3)})`;
      g.lineWidth = Math.max(1, Math.round(dpr * 0.75));
      g.strokeRect(Math.round(x - half) + 0.5, Math.round(y - half) + 0.5, half * 2, half * 2);
      if (thread) {
        g.globalAlpha = 0.4;
        g.beginPath();
        g.moveTo(x, y + half);
        g.lineTo(cx, h);
        g.stroke();
        g.globalAlpha = 1;
      }
    }
  }
}

/** The eye in five characters, for when there is no room for more. */
export function tiny(p: Pose): string {
  if (p.here < 0.5) return "";
  if (p.lid < 0.22) return "(---)";
  const pupil = p.lid < 0.6 ? "-" : p.block > 0.5 ? "▮" : p.pupil > 0.7 ? "O" : "•", at = p.x < -0.3 ? 0 : p.x > 0.3 ? 2 : 1;
  return `(${" ".repeat(at)}${pupil}${" ".repeat(2 - at)})`;
}
