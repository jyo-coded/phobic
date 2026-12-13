// A dashed line from the pupil to a frame around something. Two thin elements that are only moved, above the content and
// without ever taking a click.
import type { Spot } from "./eye.ts";
import { make } from "./picker.ts";
import type { Box } from "./sight.ts";

export class Tie {
  private line: HTMLElement;
  private frame: HTMLElement;
  private at: Box | null = null;
  private lit = 0;
  private looks = ["", ""];
  /** It still appears or fades */
  fading = false;

  constructor(over: HTMLElement, name: string) {
    over.append((this.line = make("i", `eye-tie ${name}`)), (this.frame = make("i", `eye-frame ${name}`)));
  }

  /** `glide`: ms to get there, 0 at once. Returns whether there is anything to see */
  to(goal: Box | null, from: Spot, glide: number, dt: number, strength = 1): boolean {
    const want = goal ? strength : 0;
    this.lit += (want - this.lit) * (1 - Math.exp(-dt / 70));
    this.fading = Math.abs(want - this.lit) > 0.02;
    if (this.lit < 0.02 && !goal) {
      if (this.at) this.hide();
      return false;
    }
    if (goal) {
      const k = glide && this.at ? 1 - Math.exp(-dt / glide) : 1, a = this.at ?? goal;
      this.at = { x: a.x + (goal.x - a.x) * k, y: a.y + (goal.y - a.y) * k, w: a.w + (goal.w - a.w) * k, h: a.h + (goal.h - a.h) * k };
    }
    const b = this.at!, dx = b.x + b.w / 2 - from.x, dy = b.y + b.h / 2 - from.y, long = Math.hypot(dx, dy) || 1, [cos, sin] = [Math.abs(dx / long), Math.abs(dy / long)];
    // from the edge of one frame to the edge of the other
    const start = from.r / Math.max(cos, sin), stop = Math.min(cos ? b.w / 2 / cos : Infinity, sin ? b.h / 2 / sin : Infinity), lit = this.lit.toFixed(2);
    const line = `opacity:${lit};width:${Math.max(0, long - start - stop).toFixed(1)}px;transform:translate(${from.x.toFixed(1)}px,${from.y.toFixed(1)}px) rotate(${Math.atan2(dy, dx).toFixed(4)}rad) translateX(${start.toFixed(1)}px)`;
    // on whole pixels of the screen: drawn between two of them, its corners can stay behind as single lit points
    const dpr = devicePixelRatio, whole = (v: number) => (Math.round(v * dpr) / dpr).toFixed(3);
    const frame = `opacity:${lit};width:${whole(b.w)}px;height:${whole(b.h)}px;translate:${whole(b.x)}px ${whole(b.y)}px`;
    if (line !== this.looks[0]) this.line.style.cssText = line; // only what is new: every change is work for the browser
    if (frame !== this.looks[1]) this.frame.style.cssText = frame;
    this.looks = [line, frame];
    return true;
  }

  hide() {
    this.line.style.opacity = this.frame.style.opacity = "0";
    [this.at, this.lit, this.looks] = [null, 0, ["", ""]];
  }
  /** The frame closes in while a button of the mouse is down. */
  set press(on: boolean) {
    this.frame.toggleAttribute("data-press", on);
  }
}
