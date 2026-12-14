// The eye's mind: real events decide a mood, the mood decides the pose. It draws nothing, reads nothing from the page
// and has no clock of its own, so every rule here is tested (test/mind.test.ts).
//
// The rule that matters most: a working mood needs a working agent. The eye never looks busy on its own.
import type * as C from "@core";
import { of } from "./colours.ts";
import type { Pose } from "./eye.ts";
import type { Heard } from "../../../crates/desktop/ui/src/extra.ts";
/** What you do */
export type Felt = "type" | "move" | "near" | "scroll" | "select" | "poke" | "return";
/** Places to look at. The first four are directions, the others are found on the page. */
export type Look = "you" | "away" | "down" | "side" | "words" | "tail" | "step" | "note" | "ask" | "box" | "head" | "pointer";
/** Where that is when it can't be found, or when nothing may move: right and down are positive */
const roughly: Record<Look, readonly [number, number]> = { you: [0, 0], away: [0.5, -0.75], down: [0, 0.6], side: [-0.9, 0.1], words: [-0.8, 0.1], tail: [-0.8, 0.35], step: [-0.8, 0.35], note: [-0.8, 0.35], ask: [-0.75, 0.6], box: [-0.65, 0.9], head: [-0.8, -0.85], pointer: [0, 0] };
/** `flare`: the bright form of the colour the eye has anyway */
export type Tone = "ok" | "need" | "bad" | "flare";

type Mood = {
  look: Look;
  /** 0.5 is at ease: a hunter keeps its eyes half shut, and narrows them to look closer */
  lid: number;
  pupil: number;
  /** 1: the pupil is a bar, like a cursor, because something is being written or run */
  block?: number;
  tone?: Tone;
  /** How brightly the iris burns; 1 as usual */
  fire?: number;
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
  idle: { look: "you", lid: 0.5, pupil: 0.3 },
  typing: { look: "box", lid: 0.6, pupil: 0.42, fire: 1.1 },
  quiet: { look: "pointer", lid: 0.4, pupil: 0.2, fire: 0.85 },
  drowsy: { look: "down", lid: 0.2, pupil: 0.2, fire: 0.65 },
  asleep: { look: "down", lid: 0, pupil: 0.2, fire: 0.5 },
  // the agent works
  scan: { look: "words", lid: 0.66, pupil: 0.14, fire: 1.2 },
  along: { look: "words", lid: 0.6, pupil: 0.16, fire: 1.2 },
  queued: { look: "side", lid: 0.4, pupil: 0.3, fire: 0.85 },
  loading: { look: "down", lid: 0.32, pupil: 0.14, turn: 0.5, fire: 0.8 },
  thinking: { look: "away", lid: 0.48, pupil: 0.18, stir: [0.3, 1100], turn: 0.45, fire: 1.1 },
  writing: { look: "tail", lid: 0.56, pupil: 0.28, block: 1, turn: 0.12, fire: 1.2 },
  drafting: { look: "step", lid: 0.52, pupil: 0.24, block: 1, turn: 0.25, fire: 1.2 },
  reading: { look: "step", lid: 0.54, pupil: 0.14, stir: [0.5, 170], fire: 1.15 },
  editing: { look: "step", lid: 0.42, pupil: 0.2, block: 1, fire: 1.45 },
  running: { look: "step", lid: 0.58, pupil: 0.3, block: 1, turn: 0.6, fire: 1.25 },
  reaching: { look: "step", lid: 0.74, pupil: 0.75, turn: 0.9, fire: 1.2 },
  checking: { look: "step", lid: 0.42, pupil: 0.12, stir: [0.2, 420], turn: 0.3, fire: 1.15 },
  // longer work outside of a conversation
  operating: { look: "step", lid: 0.5, pupil: 0.14, tone: "flare", turn: 1.3, fire: 1.4 },
  fetching: { look: "step", lid: 0.56, pupil: 0.3, turn: 0.5 },
  probing: { look: "step", lid: 0.7, pupil: 0.14, stir: [0.7, 300], fire: 1.2 },
  // it needs you, and waits without fidgeting
  ask: { look: "ask", lid: 0.88, pupil: 0.7, tone: "need", fire: 1.2 },
  // something happened
  greet: { look: "head", lid: 0.64, pupil: 0.45, hold: 1100 },
  passed: { look: "step", lid: 0.5, pupil: 0.45, tone: "ok", blink: true, hold: 1300 },
  failed: { look: "step", lid: 0.32, pupil: 0.08, tone: "bad", hold: 1500 },
  flinch: { look: "step", lid: 0.05, pupil: 0.05, tone: "bad", hold: 240, then: "refused" },
  refused: { look: "step", lid: 0.5, pupil: 0.08, tone: "bad", fire: 1.2, hold: 1900 },
  link: { look: "side", lid: 0.74, pupil: 0.75, tone: "ok", hold: 700 },
  declined: { look: "down", lid: 0.3, pupil: 0.3, fire: 0.7, hold: 2000 },
  done: { look: "tail", lid: 0.6, pupil: 0.45, blink: true, hold: 1500 },
  stopped: { look: "box", lid: 0.36, pupil: 0.3, hold: 1000 },
  undone: { look: "head", lid: 0.56, pupil: 0.4, turn: -7, hold: 900 },
  unlocked: { look: "you", lid: 0.92, pupil: 0.05, tone: "flare", turn: 5, fire: 1.8, hold: 1500 },
  locked: { look: "you", lid: 0.5, pupil: 0.3, turn: -5, blink: true, hold: 1000 },
  poked: { look: "pointer", lid: 0.82, pupil: 0.85, blink: true, hold: 1400 },
  noticed: { look: "note", lid: 0.6, pupil: 0.3, hold: 1200 },
  ready: { look: "you", lid: 0.74, pupil: 0.6, tone: "ok", blink: true, hold: 1800 },
} satisfies Record<string, Mood>;
export type MoodName = keyof typeof moods;

const steps: Record<string, MoodName> = { read_file: "reading", list_dir: "reading", search: "reading", write_file: "editing", edit_file: "editing", run_command: "running", fetch_url: "reaching" };
/** How long it rests before it gets tired, and sleeps (ms) */
const TIRED = 75_000, ASLEEP = 83_000;
/** Your pointer rests this long, and the eye looks at you instead. While it has work, it goes back to that sooner (ms) */
const STARE = 3000, BACK = 1200;
const ease = (t: number) => t * t * (3 - 2 * t);

export class Mind {
  pose: Pose = { lid: 0, open: 0, x: 0, y: 0, pupil: 0.3, block: 0, green: 0, grey: 1, tint: 0, fire: 0.5, spin: 0, here: 0 };
  mood: MoodName = "asleep";
  tone: Tone = "flare";
  /** What the refusal switch really is at. Nothing else gives the eye its colour */
  stance: C.Stance = "unknown";
  look: Look = "you";
  /** Poses only, no movement */
  still = false;
  /** Blinks, glances, follows the pointer, dozes off */
  lively = true;
  /** Reads your request when it arrives */
  scans = true;
  /** A line runs from it to your pointer, so that is where it looks */
  led = false;
  /** You asked it to read with you. Only a question or the agent's own work comes before that */
  along = false;

  private run: C.RunState = "idle";
  private step: MoodName = "thinking";
  private asked = new Set<number>();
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
      Object.assign(this, { run: e.run, stance: e.stance, flash: null, step: "thinking" });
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
      case "stance": {
        // something was switched: not if it only became known, or isn't known any more
        if (e.stance !== this.stance && e.stance !== "unknown" && this.stance !== "unknown") this.show(e.stance === "on" ? "locked" : "unlocked", now);
        this.stance = e.stance;
        break;
      }
      case "session": {
        if (e.state === "working" && (this.run === "idle" || this.run === "loading" || this.run === "queued") && this.step !== "scan") this.step = "thinking";
        this.run = e.state;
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
    const at = this.at;
    at.active = now;
    if (what === "move" || what === "near") at.move = now;
    if (what === "near") at.near = now;
    if (what === "scroll" || what === "select") return void (at.quiet = now + 5000); // you are busy with the text: it narrows
    if (what === "type") at.type = now;
    if (what === "poke") this.show("poked", now);
    if (what === "return" && this.run === "idle") this.show("greet", now);
    if (what !== "move" && what !== "near") at.quiet = -Infinity;
  }

  /** Moves the pose on. Returns how long nothing will change: 0 to go on at once, Infinity until something happens. */
  tick(now: number, dt: number, aim: (look: Look) => readonly [number, number] | null): number {
    const { pose: p, at } = this;
    if (this.flash && now >= this.flash.until) {
      const { then } = moods[this.flash.mood] as Mood;
      this.flash = null;
      if (then) this.show(then, now);
    }
    const base = this.base(now), name = base === "along" || base === "ask" ? base : (this.flash?.mood ?? base), m: Mood = moods[name];
    const life = this.lively && !this.still, shut = name === "asleep";
    if (name !== this.mood) {
      this.sleepy = this.mood === "asleep" || this.mood === "drowsy";
      this.mood = name;
      at.stir = 0;
      if (m.blink && life) at.blink = now + 160;
    }

    // Where to look. Your pointer comes first while it moves, whatever else goes on; only reading is not interrupted.
    // When it rests, the eye looks straight at you, and nothing but a movement or work makes it look away
    const free = name === "idle" || name === "quiet", patience = free ? STARE : BACK, fresh = now - at.move < patience;
    const led = this.led && !this.still && name !== "along" && name !== "scan" && fresh;
    if (name === "idle" && life && !this.led && now >= at.nextGlance) {
      if (at.nextGlance) [this.glance, at.glance] = [(["box", "head", "tail"] as const)[Math.floor(this.random() * 3)], now + 600 + this.random() * 900];
      at.nextGlance = now + 9000 + this.random() * 15_000;
    }
    this.look = led || (name === "idle" && life && fresh) ? "pointer" : name === "idle" && life && !this.led && now < at.glance ? this.glance : name === "quiet" && !fresh ? "you" : m.look;
    if (!m.stir || this.still || led) this.shift = [0, 0];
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
    if (life && !led && Math.abs(x - p.x) > 1.1 && now - at.blink > 2500) at.blink = now;
    const b = life ? (now - at.blink) / 180 : 1, blink = b <= 0 || b >= 1 ? 0 : b < 0.4 ? ease(b / 0.4) : 1 - ease((b - 0.4) / 0.6);

    let moving = b < 1;
    /** A step towards a value that covers two thirds of the way in `ms` */
    const go = (from: number, to: number, ms: number) => {
      if (this.still || Math.abs(to - from) < 0.004) return to;
      moving = true;
      return from + (to - from) * (1 - Math.exp(-dt / ms));
    };
    p.here = go(p.here, 1, 110); // it gathers before it opens
    const wide = p.here > 0.6 ? m.lid : 0, pace = this.look === "pointer" ? 34 : this.look === "tail" || this.look === "words" ? 80 : 48;
    p.open = go(p.open, wide, wide < p.open ? (name === "drowsy" ? 900 : 60) : this.sleepy ? 260 : 105);
    p.lid = p.open * (1 - blink);
    p.x = go(p.x, x + this.shift[0], pace);
    p.y = go(p.y, y + this.shift[1], pace);
    p.pupil = go(p.pupil, name === "fetching" ? 0.1 + 0.8 * (this.job?.part ?? 0) : name === "idle" && life && now - at.near < 900 ? 0.7 : m.pupil, 170); // it fills with a download, and widens when you come close
    p.block = go(p.block, m.block ?? 0, 130);
    const { iris, heat } = of(this.stance, true);
    p.green = go(p.green, iris === "green" ? 1 : 0, 260);
    p.grey = go(p.grey, iris === "grey" ? 1 : 0, 260);
    if (m.tone || heat) this.tone = m.tone ?? "flare";
    p.tint = go(p.tint, name === "operating" ? 0.2 + 0.8 * (this.job?.part ?? 0) : m.tone ? 1 : heat, 150);
    p.fire = go(p.fire, (m.fire ?? 1) + (heat ? 0.25 : 0), 190);
    if (m.turn && !this.still) p.spin += (m.turn * dt) / 1000;

    if (moving) return 0;
    if (shut) return Infinity;
    const next = [this.flash?.until ?? 0, m.stir ? at.stir : 0, life && !shut ? at.nextBlink : 0, life && name === "idle" ? at.nextGlance : 0, fresh ? at.move + patience : 0];
    // a slow turn of the iris needs few pictures: a new one whenever its edge has moved by about half a pixel
    return m.turn && !this.still ? Math.min(120, 14 / Math.abs(m.turn)) : Math.max(8, Math.min(1000, ...next.filter((t) => t > now).map((t) => t - now)));
  }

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
    if (now < this.at.quiet) return "quiet";
    const rest = now - this.at.active;
    return rest < TIRED || !this.lively ? "idle" : rest < ASLEEP ? "drowsy" : "asleep";
  }
}
