// Where things are on the page, and reading: words that are gone through, and perhaps vanish and come back. It only looks.
// The text itself is never changed, wrapped or moved, so you can select, copy and search it the whole time.
import type { Look } from "./mind.ts";

export type Box = { x: number; y: number; w: number; h: number };
type Word = { node: Text; from: number; to: number };

const $ = <T extends Element>(s: string) => document.querySelector<T>(s);
const last = (el: Element | null | undefined, s: string) => el && [...el.querySelectorAll(s)].pop();
/** The newest turn. Found from the end, so the length of a conversation doesn't matter */
const turn = () => { let t = $(".column")?.lastElementChild; while (t && !t.classList.contains("turn")) t = t.previousElementSibling; return t; };
const range = document.createRange();
const box = (r: DOMRect | undefined): Box | null => (r && (r.width || r.height) ? { x: r.x, y: r.y, w: r.width, h: r.height } : null);
const rect = (w: Word) => { range.setStart(w.node, w.from); range.setEnd(w.node, w.to); return box(range.getBoundingClientRect()); };

/** Around the text of an element, not around the whole line it stands on */
const inside = (el: Element | null) => { if (!el) return null; range.selectNodeContents(el); return box(range.getBoundingClientRect()); };

/** The last word of an element that has any text. */
function end(el?: Element | null): Box | null {
  if (!el) return null;
  const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  for (let n = walk.lastChild() as Text | null; n; n = walk.previousNode() as Text | null) {
    const cut = Math.max(0, n.length - 300), t = n.data.slice(cut).trimEnd(); // only the end: the output of a program can be very long
    if (t) return rect({ node: n, from: cut + t.search(/\S+$/), to: cut + t.length });
  }
  return null;
}

const ruler = document.createElement("canvas").getContext("2d")!;
/** Roughly where the cursor is in a text box: such boxes don't tell. */
function caret(t: HTMLTextAreaElement | null): Box | null {
  if (!t) return null;
  const r = t.getBoundingClientRect(), s = getComputedStyle(t), [left, top, line] = [s.paddingLeft, s.paddingTop, s.lineHeight].map(parseFloat);
  const room = r.width - left - parseFloat(s.paddingRight);
  ruler.font = `${s.fontWeight} ${s.fontSize} ${s.fontFamily}`;
  let row = -1, x = 0;
  for (const l of t.value.slice(0, t.selectionStart).split("\n")) { const w = ruler.measureText(l).width; row += 1 + Math.floor(w / room); x = w % room; }
  return { x: r.x + left + x - 5, y: Math.min(r.bottom - line, r.y + top + row * line - t.scrollTop), w: 10, h: line };
}

/** What the eye looks at, in window coordinates. Null: it isn't on screen. */
export function find(look: Look): Box | null {
  const b = look === "tail" ? end(last(turn(), ".prose"))
    : look === "step" ? end(last(turn(), ".act.running .term") ?? $(".column > .busy") ?? $(".page .steps .now")) ?? box((last(turn(), ".act .target") ?? $(".page .progress, .page .pulse"))?.getBoundingClientRect())
    : look === "note" ? box(last(turn(), ".notice")?.getBoundingClientRect())
    : look === "ask" ? inside($(".ask h3"))
    : look === "box" ? caret($(".composer textarea"))
    : look === "head" ? box($(".hello h1, .page h1, .bar .title")?.getBoundingClientRect())
    : null;
  if (!b) return null;
  // scrolled away, or under the message box
  const view = $(".scroll, .page")?.getBoundingClientRect(), floor = look === "tail" || look === "step" ? ($(".dock > div")?.getBoundingClientRect().top ?? innerHeight) : innerHeight;
  return view && (b.y + b.h < view.top || b.y > floor) && look !== "head" ? null : b;
}

/** Every word of an element, in the order you read them. */
function words(el: Element): Word[] {
  const out: Word[] = [], walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode() as Text | null; n; n = walk.nextNode() as Text | null)
    for (const m of n.data.matchAll(/\S+/g)) out.push({ node: n, from: m.index, to: m.index + m[0].length });
  return out;
}

/** Marks in the text: colours laid over it by the browser, without touching the text itself. */
class Mark {
  private all: Highlight | null = null;
  constructor(private name: string) { if ("highlights" in CSS) CSS.highlights.set(name, (this.all = new Highlight())); }
  add(r: AbstractRange) { this.all?.add(r); }
  drop(r: AbstractRange) { this.all?.delete(r); }
  only(r: AbstractRange | null) { this.all?.clear(); if (r) this.add(r); }
  stop() { this.all?.clear(); if ("highlights" in CSS) CSS.highlights.delete(this.name); }
}
const span = (a: Word, b: Word) => new StaticRange({ startContainer: a.node, startOffset: a.from, endContainer: b.node, endOffset: b.to });

export type Manner = {
  /** Seconds it takes at least and at most */
  seconds: [number, number];
  /** The words go as they are read, and come back */
  vanish?: boolean;
  /** Keeps what is being read on screen, until you scroll yourself */
  follow?: boolean;
  /** Called for each word that goes, as long as it is on screen */
  taken?: (at: Box, text: string) => void;
  done: () => void;
};
/** How long a word stays away, and how long it takes to cool down once it is back (ms) */
const AWAY = 2400, COOL = 130;

/** Goes through the words of some elements, at the pace of reading. What you do meanwhile doesn't matter to it: scrolling
    moves the words, and they are looked up again whenever someone asks where it is. */
export class Reading {
  private list: Word[];
  private i = -1;
  private t0 = performance.now();
  private pace: number;
  private timer: number;
  private read = new Mark("eye-read");
  private gone = new Mark("eye-gone");
  private back = [1, 2, 3].map((n) => new Mark(`eye-back-${n}`));
  private away: { range: AbstractRange; at: number; heat: number }[] = [];
  private view: HTMLElement | null;
  private mine = new AbortController();
  private free = false;

  constructor(private parts: Element[], private how: Manner) {
    this.list = parts.flatMap(words);
    this.pace = Math.max(1, this.list.length) / Math.max(how.seconds[0], Math.min(how.seconds[1], this.list.length * 0.1)) / 1000;
    this.view = parts[0]?.closest<HTMLElement>(".scroll, .page") ?? null;
    const on = { signal: this.mine.signal, passive: true, capture: true }, yours = () => (this.free = true);
    for (const t of ["wheel", "touchmove"] as const) addEventListener(t, yours, on);
    addEventListener("keydown", (e) => ["PageUp", "PageDown", "Home", "End", "ArrowUp", "ArrowDown", " "].includes(e.key) && !(e.target as Element).closest("textarea, input") && yours(), on);
    addEventListener("pointerdown", (e) => e.target === this.view && yours(), on); // the scroll bar
    this.timer = window.setInterval(() => this.go(), 50);
  }

  /** Where it reads right now. Scrolled out of sight: a flat mark at that edge */
  get at(): Box | null {
    const w = this.list[Math.min(this.i, this.list.length - 1)], b = w?.node.isConnected ? rect(w) : null;
    if (!b || !this.view) return b;
    const v = this.view.getBoundingClientRect(), floor = document.querySelector(".dock > div")?.getBoundingClientRect().top ?? v.bottom;
    return b.y + b.h < v.top ? { x: b.x, y: v.top + 5, w: 26, h: 3 } : b.y > floor ? { x: b.x, y: floor - 12, w: 26, h: 3 } : b;
  }

  stop() {
    clearInterval(this.timer);
    this.mine.abort();
    for (const m of [this.read, this.gone, ...this.back]) m.stop();
    this.list = [];
  }

  private go() {
    const now = performance.now(), { list, how } = this, n = list.length;
    // the text was drawn anew (colours of a code block, for example): find the same words again
    if (n && !list[Math.max(0, Math.min(this.i, n - 1))].node.isConnected) {
      if (this.parts.some((p) => !p.isConnected)) return this.end();
      const again = this.parts.flatMap(words);
      if (again.length === n) { this.list = again; return; }
      return this.end();
    }
    const i = Math.min(n, Math.floor((now - this.t0) * this.pace) + 1), from = this.i + 1;
    if (from < i) {
      // a few words at a glance. A glance ends where the element ends, so that marks stay in one piece of text
      this.i = i - 1;
      const range = span(list[from], list[this.i]);
      this.read.only(range);
      if (how.follow && !this.free) this.show(list[this.i]);
      if (how.vanish) {
        this.gone.add(range);
        this.away.push({ range, at: now, heat: 0 });
        if (how.taken) for (const w of list.slice(from, i).slice(0, 5)) { const b = rect(w), v = this.view?.getBoundingClientRect(); if (b && v && b.y > v.top - 4 && b.y < v.bottom) how.taken(b, w.node.data.slice(w.from, w.to)); }
      }
    } else if (from >= n) this.read.only(null);
    // what was away long enough comes back glowing, and cools down
    while (this.away.length && this.away[0].heat === 3 && now - this.away[0].at > AWAY + 3 * COOL) this.back[2].drop(this.away.shift()!.range);
    for (const a of this.away) {
      const heat = Math.min(3, Math.floor((now - a.at - AWAY) / COOL) + 1);
      if (heat <= a.heat) { if (heat < 1) break; continue; }
      (a.heat ? this.back[a.heat - 1] : this.gone).drop(a.range);
      this.back[heat - 1].add(a.range);
      a.heat = heat;
    }
    if (this.i >= n - 1 && !this.away.length && now - this.t0 > (n / this.pace)) this.end();
  }
  private end() { this.stop(); this.how.done(); }
  private show(w: Word) {
    const v = this.view, b = v && rect(w);
    if (!v || !b) return;
    const r = v.getBoundingClientRect(), floor = Math.min(r.bottom, document.querySelector(".dock > div")?.getBoundingClientRect().top ?? r.bottom), room = floor - r.top;
    if (b.y < r.top + 20 || b.y > r.top + room * 0.78) v.scrollBy({ top: b.y - r.top - room * 0.3, behavior: "smooth" });
  }
}
