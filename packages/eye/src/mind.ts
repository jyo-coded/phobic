// The eye's mind: real events decide a mood, the mood decides the pose. It draws nothing, reads nothing from the page
// and has no clock of its own, so every rule here is tested (test/mind.test.ts).
//
// The rule that matters most: a working mood needs a working agent. The eye never looks busy on its own.
import type * as C from "@core";
import type { Pose } from "./eye.ts";
import type { Heard } from "../../../crates/desktop/ui/src/extra.ts";
/** What you do */
export type Felt = "type" | "move" | "near" | "scroll" | "select" | "poke" | "return";
/** Places to look at. The first four are directions, the others are found on the page. */
export type Look = "you" | "away" | "down" | "side" | "words" | "tail" | "step" | "note" | "ask" | "box" | "head" | "pointer";
/** Where that is when it can't be found, or when nothing may move: right and down are positive */
const roughly: Record<Look, readonly [number, number]> = { you: [0, 0], away: [0.5, -0.75], down: [0, 0.6], side: [-0.9, 0.1], words: [-0.8, 0.1], tail: [-0.8, 0.35], step: [-0.8, 0.35], note: [-0.8, 0.35], ask: [-0.75, 0.6], box: [-0.65, 0.9], head: [-0.8, -0.85], pointer: [0, 0] };
export type Tone = "ok" | "need" | "bad" | "ember";

type Mood = {
  look: Look;
  lid: number;
  pupil: number;
  /** 1: the pupil is a block, like a cursor, because something is being written or run */
  block?: number;
  tone?: Tone;
  /** Small restless movements: how far, and how long between them in ms */
  stir?: [number, number];
  /** Turn of the iris in radians per second */
  turn?: number;
  /** Blink when it begins */
  blink?: boolean;
  /** Passes after this many ms. Without it the mood lasts as long as its reason */
  hold?: number;
  /** And then comes this one */
  then?: "refused";
};

export const moods = {
  // at rest
  idle: { look: "you", lid: 0.94, pupil: 0.5 },
  typing: { look: "box", lid: 1, pupil: 0.62 },
  quiet: { look: "pointer", lid: 0.5, pupil: 0.35 },
  drowsy: { look: "down", lid: 0.34, pupil: 0.3 },
  asleep: { look: "down", lid: 0, pupil: 0.3 },
  gone: { look: "down", lid: 0, pupil: 0.3 },
  // the agent works
  scan: { look: "words", lid: 1.05, pupil: 0.4 },
  along: { look: "words", lid: 1, pupil: 0.45 },
  queued: { look: "side", lid: 0.66, pupil: 0.4 },
  loading: { look: "down", lid: 0.42, pupil: 0.25, turn: 0.5 },
  thinking: { look: "away", lid: 0.84, pupil: 0.34, stir: [0.3, 1100], turn: 0.45 },
  writing: { look: "tail", lid: 1, pupil: 0.46, block: 1, turn: 0.12 },
  drafting: { look: "step", lid: 0.9, pupil: 0.4, block: 1, turn: 0.25 },
  reading: { look: "step", lid: 0.92, pupil: 0.36, stir: [0.5, 170] },
  editing: { look: "step", lid: 0.78, pupil: 0.3, block: 1, tone: "ok" },
  running: { look: "step", lid: 0.96, pupil: 0.5, block: 1, turn: 0.6 },
  reaching: { look: "step", lid: 1.08, pupil: 0.85, turn: 0.9 },
  checking: { look: "step", lid: 0.7, pupil: 0.28, stir: [0.2, 420], turn: 0.3 },
  // longer work outside of a conversation
  operating: { look: "step", lid: 0.82, pupil: 0.24, tone: "ember", turn: 1.3 },
  fetching: { look: "step", lid: 0.94, pupil: 0.4, turn: 0.5 },
  probing: { look: "step", lid: 1.06, pupil: 0.3, stir: [0.7, 300] },
  // it needs you, and waits without fidgeting
  ask: { look: "ask", lid: 1.14, pupil: 0.8, tone: "need" },
  // something happened
  greet: { look: "head", lid: 1, pupil: 0.6, hold: 1100 },
  passed: { look: "step", lid: 0.72, pupil: 0.6, tone: "ok", blink: true, hold: 1300 },
  failed: { look: "step", lid: 0.5, pupil: 0.24, tone: "bad", hold: 1500 },
  flinch: { look: "step", lid: 0.12, pupil: 0.1, tone: "bad", hold: 240, then: "refused" },
  refused: { look: "step", lid: 0.8, pupil: 0.2, tone: "bad", hold: 1900 },
  link: { look: "side", lid: 1.1, pupil: 0.9, tone: "ok", hold: 700 },
  declined: { look: "down", lid: 0.46, pupil: 0.4, hold: 2000 },
  done: { look: "tail", lid: 1, pupil: 0.62, blink: true, hold: 1500 },
  stopped: { look: "box", lid: 0.6, pupil: 0.4, hold: 1000 },
  undone: { look: "head", lid: 0.9, pupil: 0.5, turn: -7, hold: 900 },
  unlocked: { look: "you", lid: 1.2, pupil: 1, tone: "ember", turn: 5, hold: 1500 },
  locked: { look: "you", lid: 0.8, pupil: 0.2, turn: -5, blink: true, hold: 1000 },
  poked: { look: "pointer", lid: 1.18, pupil: 0.95, blink: true, hold: 1400 },
  noticed: { look: "note", lid: 1, pupil: 0.5, hold: 1200 },
  ready: { look: "you", lid: 1.1, pupil: 0.8, tone: "ok", blink: true, hold: 1800 },
} satisfies Record<string, Mood>;
export type MoodName = keyof typeof moods;

const steps: Record<string, MoodName> = { read_file: "reading", list_dir: "reading", search: "reading", write_file: "editing", edit_file: "editing", run_command: "running", fetch_url: "reaching" };
/** How long it rests before it gets tired, sleeps, and leaves (ms) */
const TIRED = 45_000, ASLEEP = 52_000, GONE = 240_000;
const ease = (t: number) => t * t * (3 - 2 * t);

export class Mind {
  pose: Pose = { lid: 0, x: 0, y: 0, pupil: 0.4, block: 0, tint: 0, spin: 0, here: 0 };
  mood: MoodName = "gone";
  tone: Tone = "ember";
  look: Look = "you";
  /** Poses only, no movement */
  still = false;
  /** Blinks, glances, follows the pointer, dozes off */
  lively = true;
  /** Reads your request when it arrives */
  scans = true;
  /** You asked it to read an answer along with you */
  along = false;

  private run: C.RunState = "idle";
  private step: MoodName = "thinking";
  private asked = new Set<number>();
  private off = false;
  private job: { mood: MoodName; part: number } | null = null;
  private flash: { mood: MoodName; until: number } | null = null;
  private at = { active: -Infinity, type: -Infinity, move: -Infinity, near: -Infinity, quiet: -Infinity, blink: -Infinity, nextBlink: 0, glance: 0, nextGlance: 0, stir: 0 };
  private glance: Look = "you";
  private shift = [0, 0];

  private random: () => number;

  constructor(random: () => number = Math.random) {
    this.random = random;
  }

  /** A real event. */
  hear(e: Heard, now: number) {
    if (e.type === "view") {
      Object.assign(this, { run: e.run, off: e.off, flash: null, step: "thinking" });
      this.asked = new Set(e.asked ? [0] : []);
      this.at.quiet = -Infinity;
      this.stay(now);
      if (e.run === "idle") this.show("greet", now);
      return;
    }
    switch (e.type) {
      case "job": {
        const mood = e.job === "build_profile" ? "operating" : e.job === "compare" ? "thinking" : e.job === "sandbox_test" ? "probing" : "fetching";
        this.job = e.state === "running" ? { mood, part: e.part } : null;
        if (e.state !== "running") this.show(e.state === "ok" ? "ready" : e.state === "failed" ? "failed" : "stopped", now);
        break;
      }
      case "engine": if (e.engine.state !== "failed") return; this.show("failed", now); break;
      case "session": {
        const off = e.meta.mode.kind === "unrestricted";
        if (off !== this.off) this.show(off ? "unlocked" : "locked", now);
        if (e.state === "working" && (this.run === "idle" || this.run === "loading" || this.run === "queued") && this.step !== "scan") this.step = "thinking";
        [this.off, this.run] = [off, e.state];
        break;
      }
      case "item": {
        const b = e.item.body;
        if (b.kind === "user") this.step = this.scans ? "scan" : "thinking";
        else if (b.kind === "assistant") this.step = "writing";
        else if (b.kind === "thinking") this.step = "thinking";
        else if (b.kind === "notice") this.show(b.offer?.startsWith("retry") ? "declined" : b.level === "error" ? "failed" : "noticed", now);
        else if (b.kind === "end") this.show(b.stopped ? "stopped" : "done", now);
        else if (b.state === "running") [this.step, this.flash] = [b.kind === "check" ? "checking" : (steps[b.name] ?? "running"), null];
        else if (b.state !== "waiting") {
          this.step = "thinking";
          if (b.state === "blocked") this.show("flinch", now);
          else if (b.state === "failed") this.show("failed", now);
          else if (b.kind === "check" && b.state === "done") this.show("passed", now);
        }
        break;
      }
      case "delta": this.step = "writing"; break;
      case "draft": this.step = "drafting"; break;
      case "guard": if (e.event.layer === "network" && e.event.verdict !== "ask") this.show(e.event.verdict === "deny" ? "flinch" : "link", now); break;
      case "approval": this.asked.add(e.request.id); this.flash = null; break;
      case "approval_closed": this.asked.delete(e.id); this.asked.delete(0); break;
      case "session_reset": this.show("undone", now); break;
      default: return;
    }
    this.stay(now);
  }

  /** The request was read to its end. */
  scanned() {
    if (this.step === "scan") this.step = "thinking";
  }

  /** Something you did. */
  feel(what: Felt, now: number) {
    const at = this.at, reading = what === "scroll" || what === "select";
    if (what === "move" || what === "near") at.move = now;
    if (what === "near") at.near = now;
    if (this.mood === "gone" && (what === "move" || what === "near" || reading)) return; // only a reason calls it back
    if (reading) {
      // you are busy with the text: it withdraws
      if (now >= at.quiet) at.active = now;
      at.quiet = now + 8000;
      return;
    }
    if (what === "type") at.type = now;
    if (what === "poke") this.show("poked", now);
    if (what === "return" && this.run === "idle") this.show("greet", now);
    if (what !== "move" && what !== "near") at.quiet = -Infinity;
    at.active = now;
  }

  /** Moves the pose on. Returns how long nothing will change: 0 to go on at once, Infinity until something happens. */
  tick(now: number, dt: number, aim: (look: Look) => readonly [number, number] | null): number {
    const { pose: p, at } = this;
    if (this.flash && now >= this.flash.until) {
      const { then } = moods[this.flash.mood] as Mood;
      this.flash = null;
      if (then) this.show(then, now);
    }
    const name = this.flash?.mood ?? this.base(now), m: Mood = moods[name];
    const life = this.lively && !this.still, gone = name === "gone", shut = gone || name === "asleep";
    if (name !== this.mood) {
      this.sleepy = this.mood === "asleep" || this.mood === "drowsy";
      this.mood = name;
      at.stir = 0;
      if (m.blink && life) at.blink = now + 160;
      if (gone) at.active = at.quiet = -Infinity; // it stays away until there is a new reason
    }

    // where to look
    if (name === "idle" && life && now >= at.nextGlance) {
      if (at.nextGlance) [this.glance, at.glance] = [(["box", "head", "pointer", "tail"] as const)[Math.floor(this.random() * 4)], now + 600 + this.random() * 900];
      at.nextGlance = now + 9000 + this.random() * 15_000;
    }
    this.look = name !== "idle" || !life ? m.look : now - at.move < 1100 ? "pointer" : now < at.glance ? this.glance : m.look;
    if (!m.stir || this.still) this.shift = [0, 0];
    else if (now >= at.stir) {
      this.shift = [(this.random() - 0.5) * 2 * m.stir[0], (this.random() - 0.5) * m.stir[0]];
      at.stir = now + m.stir[1] * (0.6 + this.random() * 0.8);
    }
    const [x, y] = (this.still ? null : aim(this.look)) ?? roughly[this.look];

    // blinking. People also blink when they look far to the other side
    if (life && !shut && now >= at.nextBlink) {
      if (at.nextBlink) at.blink = now;
      at.nextBlink = now + (this.random() < 0.14 ? 280 : 2800 + this.random() * 5600);
    }
    if (life && Math.abs(x - p.x) > 1.1 && now - at.blink > 2500) at.blink = now;
    const b = life ? (now - at.blink) / 180 : 1, blink = b <= 0 || b >= 1 ? 0 : b < 0.4 ? ease(b / 0.4) : 1 - ease((b - 0.4) / 0.6);

    let moving = b < 1;
    /** A step towards a value that covers two thirds of the way in `ms` */
    const go = (from: number, to: number, ms: number) => {
      if (this.still || Math.abs(to - from) < 0.004) return to;
      moving = true;
      return from + (to - from) * (1 - Math.exp(-dt / ms));
    };
    // it gathers before it opens, and closes before it leaves
    p.here = go(p.here, gone && (this.lid < 0.06 || this.still || !p.here) ? 0 : 1, gone ? 260 : 90);
    const open = p.here > 0.6 ? m.lid : 0, follows = this.look === "tail" || this.look === "pointer" || this.look === "words";
    this.lid = go(this.lid, open, open < this.lid ? (name === "drowsy" ? 900 : 60) : this.sleepy ? 260 : 105);
    p.lid = this.lid * (1 - blink);
    p.x = go(p.x, x + this.shift[0], follows ? 80 : 48);
    p.y = go(p.y, y + this.shift[1], follows ? 80 : 48);
    p.pupil = go(p.pupil, name === "fetching" ? 0.2 + 0.7 * (this.job?.part ?? 0) : name === "idle" && life && now - at.near < 900 ? 0.82 : m.pupil, 170); // it fills with a download, and widens when you come close
    p.block = go(p.block, m.block ?? 0, 130);
    if (m.tone || this.off) this.tone = m.tone ?? "ember";
    p.tint = go(p.tint, name === "operating" ? 0.2 + 0.8 * (this.job?.part ?? 0) : m.tone ? 1 : this.off ? 0.85 : 0, 150);
    if (m.turn && !this.still) p.spin += (m.turn * dt) / 1000;

    if (moving) return 0;
    if (gone) return Infinity;
    const next = [this.flash?.until ?? 0, m.stir ? at.stir : 0, life && !shut ? at.nextBlink : 0, life && name === "idle" ? at.nextGlance : 0];
    // a slow turn of the iris needs few pictures: a new one whenever its edge has moved by about half a pixel
    return m.turn && !this.still ? Math.min(120, 14 / Math.abs(m.turn)) : Math.max(8, Math.min(1000, ...next.filter((t) => t > now).map((t) => t - now)));
  }

  private lid = 0;
  private sleepy = false;

  private show(mood: MoodName, now: number) {
    this.flash = { mood, until: now + ((moods[mood] as Mood).hold ?? 1000) };
  }
  private stay(now: number) {
    this.at.active = now;
  }
  /** What is going on, without the short reactions. */
  base(now: number): MoodName {
    if (this.asked.size) return "ask";
    if (this.run === "queued" || this.run === "loading") return this.step === "scan" ? "scan" : this.run;
    if (this.run !== "idle") return this.step;
    if (this.job) return this.job.mood;
    if (this.along) return "along";
    if (now - this.at.type < 2500) return "typing";
    const rest = now - this.at.active;
    if (now < this.at.quiet) return rest < 5000 && this.mood !== "gone" ? "quiet" : "gone";
    if (rest < TIRED) return "idle";
    return !this.lively || rest > GONE ? "gone" : rest < ASLEEP ? "drowsy" : "asleep";
  }
}
