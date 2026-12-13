// What the eye says: the readout on its thread, and the status line. Every number comes from the core, or is counted from
// what it sent; the place of the pupil is where the pupil is.
import type { Now } from "../../../crates/desktop/ui/src/extra";
import type { Eye } from "./eye.ts";
import type { Mind, MoodName } from "./mind.ts";
import { make } from "./picker.ts";

/** What the status line calls it, after the modes of an editor */
const MODES: Partial<Record<MoodName, string>> = { scan: "READ", along: "READ", reading: "READ", queued: "WAIT", loading: "LOAD", thinking: "THINK", writing: "WRITE", drafting: "WRITE", editing: "WRITE", running: "RUN", reaching: "NET", checking: "TEST", ask: "HOLD" };
const VERBS: Partial<Record<MoodName, string>> = { scan: "your request", along: "reading with you", queued: "waiting", loading: "loading", thinking: "thinking", writing: "writing", drafting: "drafting", reading: "reading", editing: "writing", running: "running", reaching: "opening", checking: "checking", ask: "waits for you", passed: "it passes", failed: "that failed", flinch: "refused", refused: "refused", link: "connected", operating: "working on the model", fetching: "downloading", probing: "trying to break out", ready: "ready", noticed: "a note for you", declined: "declined", done: "done", stopped: "stopped", undone: "went back", unlocked: "refusals off", locked: "refusals on" };
const BARS = "▁▂▃▄▅▆▇█";

export const short = (t: string, n: number) => ((t = t.split("\n")[0]), t.length > n ? `${t.slice(0, n - 1)}…` : t);
const base = (path: string) => short(path.split(/[\\/]/).pop() || path, 26);
const count = (n: number, what: string) => `${n.toLocaleString("en")} ${what}${n === 1 ? "" : "s"}`;
const put = (e: HTMLElement, t: string) => { if (e.textContent !== t) e.textContent = t; };

export class Telling {
  private word = make("b", "");
  private text = make("span", "");
  private figures = make("pre", "");
  /** The readout beside the eye */
  readonly read = make("div", "eye-read", this.word, this.text, this.figures);
  private parts = ["mode", "path", "echo", "side"].map((n) => make("span", n));
  /** The status line */
  readonly line = make("div", "eye-line", ...this.parts);
  /** When the turn began, how many words were written, the address or command of the last decision, tokens a second, and
      longer work outside of a conversation: its words, and how much of it is done */
  facts = { began: 0, words: 0, step: "", speed: 0, job: "", part: 0 };
  /** Bytes that came in, one number for each tenth of a second */
  private flow = new Array<number>(26).fill(0);
  private slot = 0;
  private bytes: Uint8Array = new Uint8Array();
  private coder = new TextEncoder();
  private told = 0;
  /** It spoke a moment ago, and what it said may be out of date by now: ms until it can speak again */
  late = Infinity;

  constructor(private now: () => Now, private mind: Mind) {}

  /** Something the core just sent. */
  took(text: string) {
    const b = this.coder.encode(text);
    this.slide(performance.now());
    this.flow[this.flow.length - 1] += b.length;
    this.bytes = b.length >= 8 ? b.slice(-8) : new Uint8Array([...this.bytes, ...b]).slice(-8);
  }
  private slide(now: number) {
    const s = Math.floor(now / 100);
    for (let n = Math.min(this.flow.length, s - this.slot); n > 0; n--) { this.flow.shift(); this.flow.push(0); }
    this.slot = s;
  }

  private seconds() { return `${Math.max(0, Math.round((performance.now() - this.facts.began) / 1000))} s`; }
  private detail(m: MoodName): string {
    const n = this.now(), { words, step, speed, job } = this.facts, last = n.open?.items.findLast((i) => i.body.kind === "tool" || i.body.kind === "check")?.body as any;
    if (m === "loading") return n.engine.state === "loading" ? short(n.engine.model, 24) : "";
    if (m === "thinking") return this.seconds();
    if (m === "writing") return `${count(words, "word")}  ${this.seconds()}`;
    if (m === "drafting") return n.draft ? [base(n.draft.target), n.draft.lines ? count(n.draft.lines, "line") : ""].filter(Boolean).join("  ") : "";
    if (m === "ask") return short(n.approvals.find((a) => a.session === n.open?.meta.id)?.target ?? "", 26);
    if (m === "done") return speed ? `${Math.round(speed)} tokens/s` : "";
    if (m === "operating" || m === "fetching") return job;
    if (m === "link" || m === "flinch" || m === "refused") return short(step, 26);
    if (last && (m === "reading" || m === "editing" || m === "reaching" || m === "failed")) return last.target ? base(last.target) : "";
    if (last && (m === "running" || m === "checking" || m === "passed")) return short(last.target ?? last.command, 26);
    return "";
  }

  /** The readout: what is going on in words, and figures if you want them: where the pupil is, the last bytes that came
      from the model or a program, and how many of them in each tenth of a second. Returns whether there is one */
  tell(now: number, eye: Eye, gauge: boolean): boolean {
    const m = this.mind.mood, v = VERBS[m], p = this.mind.pose, on = p.here > 0.8 && p.open > 0.12 && (!!v || gauge);
    this.read.classList.toggle("on", on);
    const rest = 110 - (now - this.told);
    this.late = on && rest > 0 ? rest : Infinity;
    if (!on || rest > 0) return on;
    this.told = now;
    put(this.word, v ?? "");
    put(this.text, v ? this.detail(m) : "");
    this.slide(now);
    const { flow, bytes, facts: { part } } = this, most = Math.max(24, ...flow), done = Math.round(part * 20);
    const runs = flow.some(Boolean) ? [[...bytes].map((b) => b.toString(16).padStart(2, "0")).join(" "), flow.map((f) => BARS[f ? Math.max(1, Math.min(7, Math.round((f / most) * 7))) : 0]).join("")] : part ? [`${"█".repeat(done)}${"░".repeat(20 - done)} ${Math.round(part * 100)}%`] : ["None"];
    put(this.figures, gauge ? [`['pupil:u'] ${(eye.spot.x / eye.width).toFixed(7)}`, `['pupil:v'] ${(eye.spot.y / eye.height).toFixed(7)}`, ...runs].join("\n") : "");
    return on;
  }

  /** The status line: the mode, where you are, the last step as a command, and a figure. */
  status() {
    const [mode, path, , side] = this.parts, n = this.now(), m = this.mind.base(performance.now()), working = !!n.open && n.open.state !== "idle";
    // asking for the selection has the browser lay out the page at once: not with every word that is written
    const sel = working ? null : document.getSelection(), picked = !sel || sel.isCollapsed ? 0 : sel.toString().length;
    const box = document.activeElement as HTMLTextAreaElement | null, typing = box?.matches(".composer textarea") && (box.value || m === "typing"), name = MODES[m] ?? (picked ? "VISUAL" : typing ? "INSERT" : "NORMAL");
    put(mode, name);
    mode.dataset.mode = name;
    put(path, n.open ? `${n.open.project.path.replace(/^[A-Z]:\\Users\\[^\\]+/i, "~").replace(/\\/g, "/")}${n.open.branch ? `  ${n.open.branch}` : ""}` : "");
    put(side, picked && !working ? count(picked, "character") : working ? this.seconds() : this.facts.speed ? `${Math.round(this.facts.speed)} tokens/s` : "");
  }
  echo(text: string) { put(this.parts[2], text); }
}
