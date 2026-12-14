// The start of the package: puts the eye, its lines, the characters in the message box, the status line and the look into
// the places the app offers, and connects them to what really happens. stop() takes all of it away again.
import type * as C from "@core";
import type { Extra, Heard, Host, Place } from "../../../crates/desktop/ui/src/extra";
import css from "../style.css?inline";
import { of } from "./colours.ts";
import { Eye, tall, type RGB, type Spot } from "./eye.ts";
import { Field, type Look as FieldLook } from "./field.ts";
import { Mind, moods, type Look, type MoodName } from "./mind.ts";
import { forget, next } from "./pace.ts";
import { all, button, close, make, open, paint, type Choice } from "./picker.ts";
import { find, Reading, type Box } from "./sight.ts";
import { short, Telling } from "./telling.ts";
import { themes, tokens, type Theme } from "./themes.ts";
import { Tie } from "./tie.ts";

const CODE = '"Eye Code"', FACES = [["Eye Text", "text"], ["Eye Code", "code"]] as const;
const NOISE = "░▒▓/\\<>+=*#%&@$0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ", some = () => NOISE[Math.floor(Math.random() * NOISE.length)];
const SMALLEST = 140, LARGEST = 440;
/** A step of the agent as you would type it */
const ECHO: Record<string, string> = { read_file: ":e ", write_file: ":w ", edit_file: ":s ", list_dir: ":Ex ", search: "/", run_command: ":!", fetch_url: ":e " };
/** Moods in which it really follows something, and what it can follow */
const SHOWN = new Set<MoodName>(["scan", "along", "writing", "drafting", "reading", "editing", "running", "reaching", "checking", "ask", "failed", "passed", "flinch", "refused", "operating", "fetching", "probing", "typing"]);
const SEEN = new Set<Look>(["words", "tail", "step", "ask", "box"]);
/** What comes before the eye when you reach for it */
const CONTENT = "button, a, input, textarea, select, [role=slider], .code, .term, .diff, .card, .composer, .ask, .queue, .notice, .act, .menu, .veil, .panel, .toast, .eye-pick, .grip, .engine, .entry, .eye-line";

const $ = (s: string) => document.querySelector<HTMLElement>(s);
const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));

export function start(host: Host, first: C.Effects): Extra {
  const root = document.documentElement, { stage, over } = host, end = new AbortController(), quiet = { signal: end.signal, passive: true };
  const slow = matchMedia("(prefers-reduced-motion: reduce)"), mind = new Mind(), telling = new Telling(host.now, mind), { facts } = telling;
  const plain = root.dataset.theme === "light" ? "whitegold" : "blackmoney"; // the theme until you choose one
  let fx = first, eye: Eye | null = null, reading: Reading | null = null, gone = false;
  /** How it may move. Set before anything happens, so that nothing moves even once when it must not */
  const manner = () => { const still = fx.calm || slow.matches; Object.assign(mind, { still, lively: fx.idle, scans: fx.eye && fx.scan && !still }); };
  manner();

  // ---------------------------------------------------------------- what is put into the page
  const style = make("style", "", css), body = make("div", "eye-body", telling.read), corner = make("i", "eye-corner"), flights = make("div", "eye-flights");
  stage.append(style, body, telling.line);
  over.append(flights, corner);
  const gaze = new Tie(over, "gaze"), leash = new Tie(over, "leash");
  const here = import.meta.url; // the fonts lie beside this file, wherever the package is
  const faces = FACES.map(([name, file]) => new FontFace(name, `url("${new URL(`../fonts/Recursive-${file}.woff2`, here)}")`, { weight: "400 700" }));
  faces.forEach((f) => document.fonts.add(f));

  // ---------------------------------------------------------------- colours
  const named = (n: string) => themes.find((t) => t.name === n);
  let theme = named(fx.scheme) ?? named(plain)!, colours: Record<"ink" | "accent" | "ok" | "need" | "bad" | "ember", RGB> | null = null, dark = true;

  /** Puts a theme on: the colours of the window come from it, and the eye and the characters follow. */
  function dress(t: Theme) {
    theme = t;
    root.toggleAttribute("data-eye-theme", fx.theme);
    for (const [k, v] of Object.entries(tokens(t))) fx.theme ? root.style.setProperty(`--t-${k}`, `rgb(${v.join(" ")})`) : root.style.removeProperty(`--t-${k}`);
    host.mode(fx.theme ? (t.light ? "light" : "dark") : null);
    dark = root.dataset.theme !== "light";
    if (fx.theme) colours = tokens(t);
    else {
      const s = getComputedStyle($(".right") ?? root), hex = (n: string): RGB => { const v = parseInt(s.getPropertyValue(n).trim().slice(1), 16) || 0x9a9a9a; return [v >> 16, (v >> 8) & 255, v & 255]; };
      colours = { ink: hex("--ink"), accent: hex("--ink"), ok: hex("--ok"), need: hex("--need"), bad: hex("--bad"), ember: hex("--ember") };
    }
    light();
    paint(t);
    for (const f of fields.values()) f.set(sheet());
    eye = null; // drawn anew in the new colours
    settle();
  }
  /** Lines and words that come from the eye have its colour */
  const light = () => root.style.setProperty("--eye-fire", `rgb(${of(mind.stance, dark).light.join(" ")})`);
  const choice: Choice = {
    now: () => theme,
    show: (t) => { if (t !== theme) dress(t); },
    keep: (t) => { if (t !== theme) dress(t); if (fx.scheme !== t.name) host.save({ scheme: t.name }); },
  };

  // ---------------------------------------------------------------- places in the app
  const fields = new Map<HTMLElement, Field>(), choosers = new Map<HTMLElement, () => void>(), offers = new Map<HTMLElement, Place>();
  const sheet = (): FieldLook => ({ ink: colours!.ink, accent: colours!.accent, font: CODE, still: mind.still, dark });
  function furnish() {
    for (const [el, place] of offers) {
      const mine: Map<HTMLElement, unknown> = place === "field" ? fields : choosers, on = place === "field" ? fx.field : fx.theme;
      if (on === mine.has(el)) continue;
      if (on) place === "field" ? fields.set(el, new Field(el, sheet())) : choosers.set(el, (place === "theme" ? button : all)(el, choice));
      else clear(el);
    }
  }
  const clear = (el: HTMLElement) => { fields.get(el)?.stop(); fields.delete(el); choosers.get(el)?.(); choosers.delete(el); };

  // ---------------------------------------------------------------- where the eye is
  let at = { x: 0, y: 0 }, below = false;
  let drag: { size: boolean; x: number; y: number; from: { x: number; y: number; w: number }; now: { x: number; y: number; w: number }; moved: boolean } | null = null;

  /** Where you put it, or else where there is room. `above`: the room it needs over the message box, `beside`: its own
      margin on a page */
  function spot(main: DOMRect): { x: number; y: number; w: number; above?: number; beside?: number } {
    if (drag) return drag.now;
    const w = Math.min(fx.width, innerWidth * 0.6, innerHeight * 0.9);
    if (fx.place) return { w, x: fx.place[0] * (innerWidth - w), y: fx.place[1] * (innerHeight - tall(w)) };
    const dock = $(".dock > div")?.getBoundingClientRect(), inner = dock ?? $(".sheet > .page > .in, .sheet .hello")?.getBoundingClientRect();
    const right = ($(".panel")?.getBoundingClientRect().left ?? main.right) - 14, floor = main.bottom - (fx.line ? 26 : 2), middle = main.top + (floor - main.top) * 0.48;
    // a page gives it a margin of its own
    if (!dock && main.width > w + 590) return { w, x: right - w - 8, y: middle - tall(w) / 2, beside: w + 8 };
    // beside the conversation, a little smaller if need be
    const room = inner ? right - inner.right : 0, fits = Math.min(w, room - 18);
    if (inner && room > w * 0.72 + 20) return { w: fits, x: inner.right + (room - fits) / 2, y: middle - tall(fits) / 2 };
    // on the message box
    if (dock) { const half = Math.min(w, dock.width * 0.5); return { w: half, x: dock.right - half - 2, y: dock.top - tall(half) - 3, above: tall(half) + 26 }; }
    // in the corner
    const small = Math.min(w, 210);
    return { w: small, x: right - small - 14, y: floor - tall(small) - 10 };
  }
  function settle() {
    if (gone || !colours) return;
    const main = $(".sheet")?.getBoundingClientRect(), to = fx.eye && main ? spot(main) : null;
    if (main) telling.line.style.cssText = `left:${main.left}px;right:${innerWidth - main.right}px`;
    for (const [name, v] of [["--above-dock", to?.above], ["--eye-room", to?.beside]] as const) v ? root.style.setProperty(name, `${v}px`) : root.style.removeProperty(name);
    body.hidden = !to;
    if (!to) {
      eye = null;
      body.querySelector("canvas")?.remove();
      corner.removeAttribute("data-on");
      for (const t of [gaze, leash]) t.hide();
      return;
    }
    const w = Math.round(to.w), h = tall(w);
    at = { x: Math.round(clamp(to.x, 0, innerWidth - w)), y: Math.round(clamp(to.y, 0, innerHeight - h)) };
    body.style.cssText = `transform:translate(${at.x}px,${at.y}px);width:${w}px`;
    body.dataset.read = to.above ? "left" : at.y < 104 ? "below" : "above"; // where its readout finds room
    corner.style.translate = `${at.x + w - 15}px ${at.y + h - 15}px`;
    if (eye?.width !== w) {
      body.querySelector("canvas")?.remove();
      eye = new Eye(w, CODE, colours.ink, dark);
      eye.feed(feed, true);
      body.prepend(eye.canvas);
    }
    beneath();
    wake(0);
  }

  const probe = document.createRange();
  /** Whether there is nothing at a point but background: no word, no button, no card. */
  function empty(x: number, y: number): boolean {
    const el = document.elementFromPoint(x, y);
    if (!el || el.closest(CONTENT)) return false;
    const c = document.caretPositionFromPoint?.(x, y), n = c?.offsetNode;
    if (n?.nodeType !== Node.TEXT_NODE) return true;
    probe.setStart(n, Math.max(0, c!.offset - 1));
    probe.setEnd(n, Math.min((n as Text).length, c!.offset + 1));
    const r = probe.getBoundingClientRect();
    return x < r.left - 3 || x > r.right + 3 || y < r.top - 2 || y > r.bottom + 2;
  }
  /** Where words or cards lie over the eye it steps back, so that they stay easy to read. */
  function beneath() {
    if (!eye) return;
    const { width: w, height: h } = eye, now = !drag && [[0.5, 0.5], [0.2, 0.55], [0.8, 0.45], [0.35, 0.3], [0.6, 0.8]].some(([u, v]) => !empty(at.x + w * u, at.y + h * v));
    if (now !== below) body.toggleAttribute("data-below", (below = now));
  }
  const sizes = new ResizeObserver(() => settle());
  const look = () => { sizes.disconnect(); for (const e of [stage, ...document.querySelectorAll(".sheet, .session, .dock > div, .sheet > .page, .sheet > .page > .in")]) sizes.observe(e); };
  const pages = new MutationObserver(look); // pages are loaded when they are first opened

  // ---------------------------------------------------------------- the moving picture
  let drawing = false, timer = 0, drew = 0, heard = 0, before = 0, tone: RGB = of(mind.stance, dark).flare, risen = 0, rush = 0;
  let pointer: (Box & { text: boolean }) | null = null, seen: Box | null = null; // now, and where it was last: the eye looks after it for a moment

  const last = { look: "you" as Look, at: 0, box: null as Box | null };
  /** Where something is. The page is measured at most 15 times a second; the eye glides in between */
  function place(l: Look): Box | null {
    if (l === "pointer") return pointer ?? seen;
    if (l === "words") return reading?.at ?? null;
    const now = performance.now();
    if (l !== last.look || now - last.at > 66) Object.assign(last, { look: l, at: now, box: fx.track || l === "ask" || l === "box" || l === "head" ? find(l) : null });
    return last.box;
  }
  /** The direction from the eye, -1 to 1 each way: it turns far for what is near, and a little more for what is far */
  const aim = (l: Look): [number, number] | null => {
    const to = place(l);
    if (!to || !eye) return null;
    const bend = (v: number) => v / Math.hypot(1, v);
    return [bend((to.x + to.w / 2 - at.x - eye.width / 2) / 240), bend((to.y + to.h / 2 - at.y - eye.height / 2) / 190)];
  };
  const pupil = (): Spot => ({ x: at.x + eye!.spot.x, y: at.y + eye!.spot.y, r: eye!.spot.r });
  const busy = () => (host.now().open?.state ?? "idle") !== "idle" || !!facts.job;

  /** The line to your pointer. The frame goes around the arrow, whose tip is the pointer, or around a text cursor.
      It is bright while the iris looks at your pointer, and steps back when the eye looks at you or at its work */
  function drawLeash(dt: number) {
    if (!eye) return;
    const on = pointer && fx.pointer && !mind.still && !drag && mind.pose.open > 0.1;
    leash.to(on ? { x: pointer!.x - (pointer!.text ? 12 : 8), y: pointer!.y - (pointer!.text ? 13 : 6), w: 24, h: 26 } : null, pupil(), 0, dt, mind.look === "pointer" ? 1 : 0.45);
  }

  const alive = () => !gone && !!eye && !document.hidden;
  function tick(t: number) {
    drawing = false;
    if (!alive() || !eye) return;
    const dt = before ? Math.min(60, t - before) : 16, { x, y, lid } = mind.pose, wait = mind.tick(t, dt, aim), p = mind.pose, speed = (Math.abs(p.x - x) + Math.abs(p.y - y) + Math.abs(p.lid - lid)) / dt;
    // its characters rise: as fast as new ones come while the model writes, slowly otherwise
    const rises = fx.rise && !mind.still && p.lid > 0.06;
    if (rises && t >= risen) { eye.rise(); risen = t + (rush > 0 ? (rush--, 34) : eye.waiting > 2 ? 80 : busy() ? 190 : document.hasFocus() ? 420 : 900); }
    const want = mind.tone === "flare" ? of(mind.stance, dark).flare : colours![mind.tone], k = p.tint < 0.05 ? 1 : 1 - Math.exp(-dt / 110);
    tone = [tone[0] + (want[0] - tone[0]) * k, tone[1] + (want[1] - tone[1]) * k, tone[2] + (want[2] - tone[2]) * k];
    body.toggleAttribute("data-along", mind.along);
    const side = body.dataset.read, says = telling.tell(t, eye, fx.gauge);
    eye.draw(p, tone, SHOWN.has(mind.mood) ? 1 : 0.45, !says ? null : side === "left" ? [0, eye.height * 0.58] : [eye.width / 2, side === "below" ? eye.height : 0]);
    // the line to its work stays, also while it glances at your pointer
    const own: Look = moods[mind.mood].look, work = !mind.still && mind.pose.open > 0.2 && SEEN.has(own) && SHOWN.has(mind.mood) ? place(own) : null;
    const seeing = gaze.to(work ? { x: work.x - 4, y: work.y - 1, w: Math.max(10, work.w + 8), h: work.h + 2 } : null, pupil(), 45, dt, mind.mood === "typing" ? 0.5 : 1);
    drawLeash(dt);
    // Only as many pictures as you can see: a new one for every pixel and a half that the iris or a lid moves, at most
    // about 70 a second and at least 25.
    // While the core keeps sending, its words have the window drawn anyway: the eye is drawn with them (see host.on), and
    // the timer only bridges the pauses. On its own timer it would double the number of pictures.
    const flows = t - heard < 150, pause = Math.min(wait && !seeing ? wait : flows ? (speed > 0.008 ? 8 : 70) : clamp(5.4 / (speed * eye.width) - 8, 8, 30), rises && !flows ? Math.max(16, risen - t) : Infinity, leash.fading ? 16 : Infinity, telling.late);
    before = pause < 80 ? t : 0;
    drew = t;
    if (pause < Infinity) timer = window.setTimeout(wake, pause, 0);
  }
  /** Something changed. `least`: ms since the last picture, before another one is worth it */
  function wake(least = 30) {
    if (drawing || !alive() || performance.now() - drew < least) return;
    clearTimeout(timer);
    drawing = true;
    next(mind, tick);
  }

  // ---------------------------------------------------------------- what happens
  let feed = "reading the code so you don't have to look for it", beat = 0;

  /** Another text to be made of: it comes in from below, quickly. */
  function show(text: string) {
    feed = text.slice(-3000);
    eye?.feed(feed, mind.still);
    if (!mind.still) rush = 26;
  }
  /** Something the core just sent: into the eye, and into the figures beside it. */
  function took(text: string) {
    const now = performance.now();
    feed = (feed + text).slice(-3000);
    eye?.push(text);
    telling.took(text);
    if (now - beat > 110) [root.dataset.eyeBeat, beat] = [String((Number(root.dataset.eyeBeat ?? 0) + 1) % 4), now];
  }
  const status = () => { if (!gone && fx.line) telling.status(); };
  const clock = window.setInterval(() => { if (!document.hidden && host.now().open?.state !== "idle") status(); }, 1000);

  function follow(e: Heard, now: number) {
    if (e.type === "view") {
      Object.assign(facts, { began: now, step: "", speed: 0, job: "", part: 0 });
      stopReading();
      close();
      telling.echo("");
      const items = host.now().open?.items, last = items?.findLast((i) => i.body.kind === "end")?.body, said = items?.findLast((i) => i.body.kind === "assistant")?.body;
      if (last?.kind === "end") facts.speed = last.tokens_per_s;
      if (said?.kind === "assistant") show(said.text);
      wipe();
      look();
      settle();
    } else if (e.type === "item") {
      const b = e.item.body;
      if (b.kind === "user") {
        Object.assign(facts, { began: now, words: 0 });
        show(b.text);
        stopReading();
        const done = () => { reading = null; mind.scanned(); status(); wake(); };
        if (mind.scans) requestAnimationFrame(() => { const el = $(`[data-item="${e.item.id}"] .words`); if (!el || gone) return done(); reading = new Reading([el], { seconds: [0.3, 1.5], done }); wake(); });
        else mind.scanned();
      } else if (b.kind === "assistant") facts.words = b.text.split(/\s+/).length;
      else if (b.kind === "tool" || b.kind === "check") {
        const [name, t] = b.kind === "check" ? ["run_command", b.command] : [b.name, b.target];
        if (b.state === "running") eye?.push(t);
        else if (b.output && name !== "run_command") took(b.output.slice(0, 1200));
        telling.echo(`${ECHO[name] ?? ":"}${short(t, 70)}${b.kind === "tool" && b.added + b.removed ? `  +${b.added} −${b.removed}` : ""}${b.state === "failed" ? "  failed" : b.state === "blocked" ? "  refused" : ""}`);
        if (b.state === "blocked") facts.step = t;
      } else if (b.kind === "end") facts.speed = b.tokens_per_s;
    } else if (e.type === "delta") {
      facts.words += e.text.split(/\s+/).length - 1;
      if (mind.along) stopReading();
      took(e.text);
    } else if (e.type === "output") took(e.text);
    else if (e.type === "guard" && e.event.layer === "network") facts.step = e.event.target;
    else if (e.type === "job") Object.assign(facts, e.state === "running" ? { job: e.text || facts.job || " ", part: e.part } : { job: "", part: 0 });
  }

  function stopReading() {
    reading?.stop();
    reading = null;
    if (mind.along) { mind.along = false; status(); }
  }

  /** Words on their way into the eye. A few elements, used again and again */
  const flock: { e: HTMLElement; x: number; y: number; t: number }[] = [];
  const FLIGHT = 520;
  /** A word that was read flies into the eye, half of it loose characters by now. */
  function fly(b: Box, text: string) {
    eye?.push(text);
    if (!eye || mind.still) return;
    const t = performance.now(), free = flock.find((f) => t - f.t > FLIGHT) ?? (flock.length < 14 ? (flock.push({ e: flights.appendChild(make("b", "")), x: 0, y: 0, t: 0 }), flock.at(-1)!) : null);
    if (!free) return;
    Object.assign(free, { x: b.x, y: b.y + b.h * 0.12, t });
    free.e.textContent = Array.from(text.slice(0, 14), (c, i) => (i % 2 ? some() : c)).join("");
    free.e.style.fontSize = `${Math.min(14, b.h * 0.72).toFixed(1)}px`;
    next(flock, glide);
  }
  /** It hesitates, rises a little, and is drawn in. */
  function glide(t: number) {
    if (!eye) return;
    const to = pupil();
    let more = false;
    for (const f of flock) {
      const k = (t - f.t) / FLIGHT;
      if (k >= 1) { if (f.e.style.opacity !== "0") f.e.style.opacity = "0"; continue; }
      const pull = Math.max(0, k) ** 2.6, lift = 5 * Math.sin(Math.min(1, Math.max(0, k) * 2) * Math.PI);
      f.e.style.cssText = `font-size:${f.e.style.fontSize};opacity:${(0.95 - 0.7 * pull).toFixed(2)};transform:translate(${(f.x + (to.x - 4 - f.x) * pull).toFixed(1)}px,${(f.y + (to.y - f.y) * pull - lift).toFixed(1)}px) scale(${(1 - 0.88 * pull).toFixed(3)})`;
      more = true;
    }
    if (more) next(flock, glide);
  }

  /** A band of loose characters passes over a page that was just opened: quick, but slow enough to be seen. */
  function wipe() {
    const r = $(".sheet")?.getBoundingClientRect();
    if (!fx.zap || mind.still || !r?.width) return;
    const cols = Math.ceil(r.width / 6.9), band = make("div", "eye-wipe");
    band.style.cssText = `left:${r.left}px;top:${r.top}px;width:${r.width}px;height:${r.height}px`;
    band.textContent = Array.from({ length: Math.ceil(r.height / 20) }, () => Array.from({ length: cols }, () => (Math.random() < 0.36 ? some() : " ")).join("")).join("\n");
    band.addEventListener("animationend", () => band.remove());
    stage.append(band);
  }

  // ---------------------------------------------------------------- what you do
  let under: Element | null = null, scrolled = 0, left = 0;
  const feel = (f: Parameters<Mind["feel"]>[0]) => { mind.feel(f, performance.now()); wake(f === "poke" ? 0 : 30); };
  const within = (x: number, y: number, near: number) => !!eye && x > at.x - near && y > at.y - near && x < at.x + eye.width + near && y < at.y + eye.height + near;
  const grab = (v: "" | "can" | "move" | "size") => { if ((root.dataset.eyeGrab ?? "") !== v) v ? (root.dataset.eyeGrab = v) : delete root.dataset.eyeGrab; };

  const track = (e: PointerEvent) => {
    const t = e.target instanceof Element ? e.target : null, { clientX: x, clientY: y } = e;
    if (drag) {
      const dx = x - drag.x, dy = y - drag.y, { from } = drag;
      drag.moved ||= Math.hypot(dx, dy) > 4;
      pointer = { x, y, w: 0, h: 0, text: false };
      mind.led = true;
      if (!drag.moved) return;
      drag.now = drag.size ? { ...from, w: clamp(from.w + Math.max(dx, dy * 1.6), SMALLEST, Math.min(LARGEST, innerWidth - from.x)) } : { x: from.x + dx, y: from.y + dy, w: from.w };
      return settle();
    }
    const moved = !pointer || x !== pointer.x || y !== pointer.y; // the system also reports a pointer that only lies there
    if (!pointer || t !== under) { under = t; pointer = { x, y, w: 0, h: 0, text: !!t && /text|resize|crosshair/.test(getComputedStyle(t).cursor) }; } else Object.assign(pointer, { x, y });
    seen = pointer;
    next(leash, () => {
      if (!pointer || gone) return;
      corner.toggleAttribute("data-on", within(pointer.x, pointer.y, 14));
      grab(under !== corner && within(pointer.x, pointer.y, -8) && empty(pointer.x, pointer.y) ? "can" : "");
      if (alive()) drawLeash(14);
    });
    mind.led = fx.pointer;
    if (moved) mind.feel(within(x, y, 30) ? "near" : "move", performance.now());
    wake(); // the iris goes with the line; see tick() for how many pictures that takes
  };
  addEventListener("pointermove", track, quiet);
  const away = () => { pointer = under = null; mind.led = false; grab(""); corner.removeAttribute("data-on"); wake(0); };
  root.addEventListener("pointerleave", away, quiet);

  addEventListener("pointerdown", (e) => {
    const { clientX: x, clientY: y } = e, size = e.target === corner;
    if (e.pointerType === "touch") track(e); // a finger arrives without having moved
    leash.press = true;
    if (e.button || !eye || !(size || (within(x, y, -8) && empty(x, y)))) return;
    e.preventDefault(); // no text is selected, and the message box keeps the focus
    // where there was little room it was drawn smaller. In your hand it has its own size, and stays where you hold it
    const w = size ? eye.width : Math.round(Math.min(fx.width, innerWidth * 0.6, innerHeight * 0.9)), by = w / eye.width, from = { x: x - (x - at.x) * by, y: y - (y - at.y) * by, w };
    drag = { size, x, y, from, now: from, moved: false };
    grab(size ? "size" : "move");
  }, { capture: true, signal: end.signal });
  // a finger that holds the eye doesn't scroll what lies behind it
  for (const t of ["touchstart", "touchmove"] as const) addEventListener(t, (e) => { if (drag && e.cancelable) e.preventDefault(); }, { capture: true, passive: false, signal: end.signal });
  /** You let go of the eye: it stays there. A click that didn't move it is only a poke. */
  function letGo(keep: boolean) {
    const d = drag;
    if (!d) return;
    drag = null;
    grab("");
    if (!d.moved) return keep ? feel("poke") : undefined;
    // letting go is not a click on what happens to lie under it
    const eat = (e: Event) => { e.preventDefault(); e.stopPropagation(); };
    addEventListener("click", eat, true);
    setTimeout(() => removeEventListener("click", eat, true));
    const { x, y, w } = d.now, part = (v: number, room: number) => Math.round(clamp(v / Math.max(1, room), 0, 1) * 1000) / 1000;
    if (keep) {
      const place: C.Effects["place"] = d.size && !fx.place ? null : [part(x, innerWidth - w), part(y, innerHeight - tall(w))];
      fx = { ...fx, place, width: d.size ? Math.round(w) : fx.width };
      host.save({ width: fx.width, place });
    }
    settle();
  }
  for (const t of ["pointerup", "pointercancel"] as const) addEventListener(t, (e) => { leash.press = false; letGo(t === "pointerup"); if (e.pointerType === "touch") setTimeout(away, 700); }, quiet);
  addEventListener("dblclick", (e) => { if (fx.place && within(e.clientX, e.clientY, -8) && empty(e.clientX, e.clientY)) host.save({ place: null }); }, quiet);
  addEventListener("contextmenu", (e) => {
    if (!within(e.clientX, e.clientY, -8) || !empty(e.clientX, e.clientY)) return;
    e.preventDefault();
    const size = (by: number) => () => host.save({ width: clamp(fx.width + by, SMALLEST, LARGEST) });
    host.menu({ x: e.clientX, y: e.clientY }, [
      { title: "The eye" },
      { label: "Larger", run: size(40), disabled: fx.width >= LARGEST },
      { label: "Smaller", run: size(-40), disabled: fx.width <= SMALLEST },
      { label: "Back to its own place", run: () => host.save({ place: null }), disabled: !fx.place },
      "line",
      { label: "Hide it", more: "The settings bring it back.", run: () => host.save({ eye: false }) },
    ]);
  }, { capture: true, signal: end.signal });

  addEventListener("scroll", () => { scrolled ||= window.setTimeout(() => { scrolled = 0; beneath(); }, 120); wake(); }, { ...quiet, capture: true });
  addEventListener("wheel", () => feel("scroll"), quiet);
  addEventListener("keydown", (e) => { if (e.key !== "Escape") return; if (drag) { drag.moved = true; letGo(false); } else if (mind.along) { stopReading(); wake(); } }, quiet);
  document.addEventListener("input", (e) => (e.target as Element).matches(".composer textarea") && (feel("type"), status()), quiet);
  for (const n of ["focusin", "focusout"]) document.addEventListener(n, () => setTimeout(status), quiet);
  document.addEventListener("selectionchange", () => { if (document.getSelection()?.isCollapsed === false && !document.activeElement?.matches("textarea, input")) feel("select"); status(); }, quiet);
  addEventListener("blur", () => (left = performance.now()), quiet);
  addEventListener("focus", () => performance.now() - left > 20_000 && feel("return"), quiet);
  document.addEventListener("visibilitychange", () => wake(0), quiet);
  slow.addEventListener("change", () => apply(fx), quiet);

  // ---------------------------------------------------------------- switches
  function apply(next: C.Effects) {
    const was = fx;
    fx = next;
    manner();
    mind.led = fx.pointer && !!pointer;
    root.toggleAttribute("data-eye-line", fx.line);
    root.toggleAttribute("data-eye-decode", fx.reveal && !mind.still);
    telling.line.hidden = !fx.line;
    if (!fx.eye) stopReading();
    const t = named(fx.scheme) ?? named(plain)!;
    if (!colours || t !== theme || was.theme !== fx.theme) dress(t);
    else { for (const f of fields.values()) f.set(sheet()); settle(); }
    furnish();
    status();
  }
  host.on((e) => {
    if (gone) return;
    const now = performance.now();
    mind.hear(e, now);
    if (e.type === "view" || e.type === "stance") light();
    follow(e, now);
    status();
    heard = now;
    wake(18);
  });
  void Promise.allSettled(faces.map((f) => f.load())).then(() => { if (!gone) { pages.observe($(".sheet")!, { childList: true }); look(); apply(fx); } });

  return {
    set: apply,
    fill(place, el) {
      offers.set(el, place);
      if (colours) furnish();
      return () => { clear(el); offers.delete(el); };
    },
    pick: () => (fx.theme ? open(choice) : host.save({ theme: true })),
    replay(turn) {
      if (mind.along) return stopReading(), wake();
      const parts = [...(turn ?? $(".column") ?? document.body).querySelectorAll(".prose")];
      if (!parts.length || !eye) return;
      stopReading();
      mind.along = true;
      reading = new Reading(parts, { seconds: [2.2, turn ? 18 : 60], vanish: fx.replay && !mind.still, follow: true, taken: fly, done: () => { stopReading(); wake(); } });
      feel("move"); // it opens, if it slept
      status();
      wake(0);
    },
    stop() {
      gone = true;
      end.abort();
      stopReading();
      close();
      for (const el of offers.keys()) clear(el);
      forget();
      for (const t of [timer, scrolled]) clearTimeout(t);
      clearInterval(clock);
      sizes.disconnect();
      pages.disconnect();
      faces.forEach((f) => document.fonts.delete(f));
      for (const a of [...root.attributes]) if (a.name.startsWith("data-eye")) root.removeAttribute(a.name);
      for (const n of [...root.style]) if (/^--(t-|eye-|above-dock)/.test(n)) root.style.removeProperty(n);
      stage.replaceChildren();
      over.replaceChildren();
    },
  };
}
