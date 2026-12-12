// Where things are on the page, and the light that moves over words being read. It only looks: the text itself is never
// changed, wrapped or moved, so selecting and copying work as always.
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
    : look === "ask" ? box($(".ask h3")?.getBoundingClientRect())
    : look === "box" ? caret($(".composer textarea"))
    : look === "head" ? box($(".hello h1, .page h1, .bar .title")?.getBoundingClientRect())
    : null;
  if (!b) return null;
  // scrolled away, or under the message box
  const view = $(".scroll, .page")?.getBoundingClientRect(), floor = look === "tail" || look === "step" ? ($(".dock")?.getBoundingClientRect().top ?? innerHeight) : innerHeight;
  return view && (b.y + b.h < view.top || b.y > floor) && look !== "head" ? null : b;
}

function words(el: Element): Word[] {
  const out: Word[] = [], walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode() as Text | null; n; n = walk.nextNode() as Text | null)
    for (const m of n.data.matchAll(/\S+/g)) out.push({ node: n, from: m.index, to: m.index + m[0].length });
  return out;
}

const paint = (name: string, ranges: Range[]) => { if ("highlights" in CSS) ranges.length ? CSS.highlights.set(name, new Highlight(...ranges)) : CSS.highlights.delete(name); };
const span = (a: Word, b: Word) => { const r = new Range(); r.setStart(a.node, a.from); r.setEnd(b.node, b.to); return r; };

export type Reading = { at: Box | null; stop: () => void };

/** Moves over the words of an element, at most `ms` long. `dim` also darkens what is still ahead (reading along). */
export function read(elements: Element[], ms: number, dim: boolean, done: () => void): Reading {
  const list = elements.flatMap(words), total = Math.min(ms, 240 + list.length * (dim ? 95 : 42)), started = performance.now();
  const me: Reading = { at: null, stop: () => { clearInterval(timer); paint("eye-read", []); paint("eye-ahead", []); me.at = null; } };
  let seen = -1;
  const go = () => {
    // at the pace of reading: a few words at a glance, then the next few
    const part = (performance.now() - started) / total, i = Math.min(list.length - 1, Math.floor(part * list.length));
    if (part >= 1 || !list[i]?.node.isConnected) { me.stop(); done(); return; }
    if (i === seen) return;
    const from = Math.max(0, Math.min(seen + 1, i));
    seen = i;
    me.at = rect(list[i]);
    paint("eye-read", [span(list[from], list[i])]);
    if (dim && i < list.length - 1) paint("eye-ahead", [span(list[i + 1], list[list.length - 1])]);
    if (dim && me.at && me.at.y > innerHeight * 0.62) list[i].node.parentElement?.scrollIntoView({ block: "center", behavior: "smooth" });
  };
  const timer = setInterval(go, dim ? 60 : 55);
  go();
  return me;
}
