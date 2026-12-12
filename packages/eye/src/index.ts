// The start of the package: puts the eye, the status line and the look into the place the app offers, and connects them
// to what really happens. Everything is taken away again by stop().
import type * as C from "@core";
import type { Extra, Heard, Host } from "../../../crates/desktop/ui/src/extra";
import css from "../style.css?inline";
import { Eye, tiny, type RGB } from "./eye.ts";
import { Mind, type Look, type MoodName } from "./mind.ts";
import { find, read, type Box, type Reading } from "./sight.ts";

const FONT = '"Eye Plex"';
const SIZES = [[190, 108], [236, 134], [286, 162]] as const;
const FACES = [["Regular", "400", "normal"], ["SemiBold", "600", "normal"], ["Italic-Latin1", "400", "italic"]] as const;
const NOISE = "░▒▓/\\<>+=*#%&@$0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/** What the status line calls it, after the modes of an editor */
const MODES: Partial<Record<MoodName, string>> = { scan: "READ", reading: "READ", queued: "WAIT", loading: "LOAD", thinking: "THINK", writing: "WRITE", drafting: "WRITE", editing: "WRITE", running: "RUN", reaching: "NET", checking: "TEST", ask: "HOLD" };
/** A step of the agent as you would type it */
const ECHO: Record<string, string> = { read_file: ":e ", write_file: ":w ", edit_file: ":s ", list_dir: ":Ex ", search: "/", run_command: ":!", fetch_url: ":e " };
const VERBS: Partial<Record<MoodName, string>> = { scan: "your request", along: "reading along", queued: "waiting", loading: "loading", thinking: "thinking", writing: "writing", drafting: "drafting", reading: "reading", editing: "writing", running: "running", reaching: "opening", checking: "checking", ask: "waits for you", passed: "it passes", failed: "that failed", flinch: "refused", refused: "refused", link: "connected", operating: "building a profile", fetching: "downloading", probing: "trying to break out", ready: "ready", noticed: "a note for you", declined: "declined", done: "done", stopped: "stopped", undone: "went back", unlocked: "refusals off", locked: "refusals on" };

const make = (tag: string, name: string, ...inside: HTMLElement[]) => { const e = document.createElement(tag); e.className = name; e.append(...inside); return e; };
const short = (t: string, n: number) => ((t = t.split("\n")[0]), t.length > n ? `${t.slice(0, n - 1)}…` : t);
const base = (path: string) => short(path.split(/[\\/]/).pop() || path, 30);
const count = (n: number, what: string) => `${n.toLocaleString("en")} ${what}${n === 1 ? "" : "s"}`;

export function start(host: Host, first: C.Effects): Extra {
  const root = document.documentElement, { stage } = host, over = new AbortController(), quiet = { signal: over.signal, passive: true };
  const still = matchMedia("(prefers-reduced-motion: reduce)"), mind = new Mind();
  let fx = first, eye: Eye | null = null, reading: Reading | null = null, gone = false;

  // ---------------------------------------------------------------- what is put into the page
  const style = make("style", ""), text = make("span", ""), word = make("b", ""), say = make("div", "eye-say", word, text), body = make("div", "eye-body", say);
  const sight = make("i", "eye-sight"), mark = make("i", "eye-mark");
  const [mode, path, echo, small, side] = ["mode", "path", "echo", "small", "side"].map((n) => make("span", n)), line = make("div", "eye-line", mode, path, echo, small, side);
  style.textContent = css;
  stage.append(style, sight, mark, body, line);
  const here = import.meta.url; // the fonts lie beside this file, wherever the package is
  const faces = FACES.map(([file, weight, slant]) => new FontFace("Eye Plex", `url("${new URL(`../fonts/IBMPlexMono-${file}.woff2`, here)}")`, { weight, style: slant }));
  faces.forEach((f) => document.fonts.add(f));

  // ---------------------------------------------------------------- colours and place
  let colours: Record<string, RGB> = {}, at = { x: 0, y: 0 }, me = at, origin = { x: 0, y: 0 };
  const colour = (name: string): RGB => { const n = parseInt(getComputedStyle(stage).getPropertyValue(name).trim().slice(1), 16) || 0xd8d4b4; return [(n >> 16) & 255, (n >> 8) & 255, n & 255]; };

  /** Finds the free margin beside the content. Without enough room there is no eye: the content comes first. */
  function settle() {
    if (gone) return;
    const [w, h] = SIZES[Math.min(3, Math.max(1, fx.size)) - 1], sheet = (origin = stage.getBoundingClientRect());
    const area = document.querySelector(".session, .sheet > .page")?.getBoundingClientRect();
    const room = fx.eye && !!area && area.width > w + 590;
    root.toggleAttribute("data-eye-room", room);
    root.style.setProperty("--eye-room", `${w + 30}px`);
    body.hidden = !room;
    if (!room || !area) { // it goes on in the status line
      eye = null;
      body.querySelector("canvas")?.remove();
      me = { x: sheet.right - 90, y: sheet.bottom - 12 };
      hideSight();
      return wake();
    }
    put(small, "");
    const content = document.querySelector(".session .column, .sheet > .page > .in")?.getBoundingClientRect();
    at = { x: Math.min((content?.right ?? area.right) + 22, area.right - w - 20) - sheet.x, y: Math.max(40, sheet.height * 0.46 - h / 2) };
    me = { x: sheet.x + at.x + w / 2, y: sheet.y + at.y + h / 2 };
    body.style.transform = `translate(${Math.round(at.x)}px, ${Math.round(at.y)}px)`;
    body.style.width = `${w}px`;
    const ink = colour("--ink");
    if (eye && eye.width === w && colours.ink?.join() === ink.join()) return;
    colours = { ink, ok: colour("--ok"), need: colour("--need"), bad: colour("--bad"), ember: colour("--ember") };
    body.querySelector("canvas")?.remove();
    eye = new Eye(w, h, FONT, ink, root.dataset.theme !== "light");
    body.prepend(eye.canvas);
    eye.write(feed);
    wake();
  }
  const sizes = new ResizeObserver(settle);
  const look = () => { sizes.disconnect(); for (const e of [stage, ...document.querySelectorAll(".session, .sheet > .page, .session .column")]) sizes.observe(e); };

  // ---------------------------------------------------------------- the moving picture
  let frame = 0, timer = 0, due = 0, before = 0, said = 0, target: Box | null = null, looked = 0, lookedAt: Look = "you", pointer: Box | null = null;
  let tone: RGB = [255, 144, 85], spot: Box | null = null, lit = 0;

  const aim = (l: Look): [number, number] | null => {
    const now = performance.now();
    if (l === "words") target = reading?.at ?? target;
    else if (l === "pointer") target = pointer;
    // the page is measured at most 15 times a second; the eye glides in between
    else if (l !== lookedAt || now - looked > 66) [target, looked] = [fx.track || l === "ask" || l === "box" || l === "head" ? find(l) : null, now];
    lookedAt = l;
    if (!target) return null;
    const bend = (v: number) => Math.atan(v) / 1.15;
    return [bend((target.x + target.w / 2 - me.x) / 260), bend((target.y + target.h / 2 - me.y) / 210)];
  };
  const hideSight = () => { sight.style.opacity = mark.style.opacity = "0"; spot = null; lit = 0; };

  /** The dashed line from the pupil to what it looks at, and the frame around that. Both lie behind the text. */
  function drawSight(dt: number): boolean {
    const p = mind.pose, on = eye && target && !mind.still && p.lid > 0.45 && SEEN.has(mind.look) && (SHOWN.has(mind.mood) || mind.mood === "typing");
    lit += ((on ? (mind.mood === "typing" ? 0.45 : 1) : 0) - lit) * (1 - Math.exp(-dt / 70));
    if (lit < 0.02 || !eye) { if (spot) hideSight(); return false; }
    if (on) {
      const t = { x: target!.x - origin.x - 4, y: target!.y - origin.y - 1, w: Math.max(10, target!.w + 8), h: target!.h + 2 }, k = 1 - Math.exp(-dt / 45);
      spot = spot ? { x: spot.x + (t.x - spot.x) * k, y: spot.y + (t.y - spot.y) * k, w: spot.w + (t.w - spot.w) * k, h: spot.h + (t.h - spot.h) * k } : t;
    }
    if (!spot) return false;
    const x = at.x + eye.spot.x, y = at.y + eye.spot.y, dx = spot.x + spot.w / 2 - x, dy = spot.y + spot.h / 2 - y, long = Math.hypot(dx, dy) || 1;
    const edge = Math.min(dx ? (spot.w / 2) * (long / Math.abs(dx)) : Infinity, dy ? (spot.h / 2) * (long / Math.abs(dy)) : Infinity);
    sight.style.cssText = `opacity:${(lit * 0.5).toFixed(2)};clip-path:inset(0 calc(100% - ${Math.max(0, long - edge - eye.spot.r).toFixed(1)}px) 0 0);transform:translate(${x.toFixed(1)}px,${y.toFixed(1)}px) rotate(${Math.atan2(dy, dx).toFixed(4)}rad) translateX(${eye.spot.r.toFixed(1)}px)`;
    // on whole pixels of the screen: drawn between two of them, its corners can stay behind as single lit points
    const dpr = devicePixelRatio, whole = (v: number, from = 0) => (Math.round((v + from) * dpr) / dpr - from).toFixed(3);
    mark.style.cssText = `opacity:${(lit * 0.75).toFixed(2)};width:${whole(spot.w)}px;height:${whole(spot.h)}px;transform:translate(${whole(spot.x, origin.x)}px,${whole(spot.y, origin.y)}px)`;
    return true;
  }

  const alive = () => !gone && fx.eye && (!!eye || fx.line);
  function tick(t: number) {
    frame = 0;
    if (!alive()) return;
    const dt = before ? Math.min(60, t - before) : 16, { x, y, lid } = mind.pose, wait = mind.tick(t, dt, aim), p = mind.pose;
    const seeing = drawSight(dt), speed = (Math.abs(p.x - x) + Math.abs(p.y - y) + Math.abs(p.lid - lid)) / dt;
    if (eye) {
      const want = colours[mind.tone], k = 1 - Math.exp(-dt / 110);
      tone = mind.pose.tint < 0.05 ? want : [tone[0] + (want[0] - tone[0]) * k, tone[1] + (want[1] - tone[1]) * k, tone[2] + (want[2] - tone[2]) * k];
      eye.draw(p, tone, SHOWN.has(mind.mood) ? 1 : 0.35, caption(t));
    } else {
      put(small, tiny(p));
      small.dataset.tone = p.tint > 0.5 ? mind.tone : "";
    }
    // Only as many pictures as you can see: a jump or a blink gets about 70 a second, gliding along a text half of that,
    // five characters ten. On a fast screen, one picture for every picture of the screen would cost three times as much
    const next = !eye ? Math.max(wait, 90) : wait && !seeing ? wait : speed > 0.0025 ? 8 : 30;
    before = next < 50 ? t : 0;
    due = t + next;
    if (next < Infinity) timer = window.setTimeout(wake, next, true);
  }
  /** Something changed. If the next picture is coming in a moment anyway, that is soon enough. */
  function wake(now = false) {
    if (frame || !alive() || document.hidden || (!now && due > performance.now() && due - performance.now() < 34)) return;
    clearTimeout(timer);
    frame = requestAnimationFrame(tick);
  }

  // ---------------------------------------------------------------- words: what it is made of, the caption, the line
  let feed = "reading the code so you don't have to look for it", wrote = 0, beat = 0, rows = 0, began = 0, words = 0, step = "", speed = 0, job = "";
  const put = (e: HTMLElement, t: string) => { if (e.textContent !== t) e.textContent = t; };

  /** New text runs through the eye, a few lines a second at most. */
  function show(t: string, fresh = false) {
    const now = performance.now();
    feed = t.slice(-2400);
    if (now - beat > 110) [root.dataset.eyeBeat, beat] = [String((Number(root.dataset.eyeBeat ?? 0) + 1) % 4), now];
    if (!eye || (!fresh && now - wrote < 240)) return;
    wrote = now;
    eye.write(feed, mind.still ? 0 : ++rows);
  }

  /** Every number here comes from the core or is counted from what it sent. */
  function detail(m: MoodName): string {
    const n = host.now(), s = Math.round((performance.now() - began) / 1000), last = n.open?.items.findLast((i) => i.body.kind === "tool" || i.body.kind === "check")?.body as any;
    if (m === "scan") return count(feed.trim().split(/\s+/).length, "word");
    if (m === "loading") return n.engine.state === "loading" ? short(n.engine.model, 30) : "";
    if (m === "writing") return `${count(words, "word")}  ${s} s`;
    if (m === "drafting") return n.draft ? [base(n.draft.target), n.draft.lines ? count(n.draft.lines, "line") : ""].filter(Boolean).join("  ") : "";
    if (m === "ask") return short(n.approvals.find((a) => a.session === n.open?.meta.id)?.target ?? "", 30);
    if (m === "done") return speed ? `${Math.round(speed)} tokens/s` : "";
    if (m === "operating" || m === "fetching") return job;
    if (m === "link" || m === "flinch" || m === "refused") return short(step, 30);
    if (last && (m === "reading" || m === "editing" || m === "reaching" || m === "failed")) return last.target ? base(last.target) : "";
    if (last && (m === "running" || m === "checking" || m === "passed")) return short(last.target ?? last.command, 30);
    return "";
  }
  function caption(now: number): boolean {
    const m = mind.mood, v = VERBS[m], on = !!v && mind.pose.here > 0.8;
    say.classList.toggle("on", on);
    if (v && (word.textContent !== v || now - said > 150)) { put(word, v); put(text, detail(m)); said = now; }
    return on;
  }

  function status() {
    if (gone || !fx.line) return;
    const n = host.now(), sel = document.getSelection(), picked = !sel || sel.isCollapsed ? 0 : sel.toString().length, m = mind.base(performance.now()), working = !!n.open && n.open.state !== "idle";
    const box = document.activeElement as HTMLTextAreaElement | null, typing = box?.matches(".composer textarea") && (box.value || m === "typing"), name = MODES[m] ?? (picked ? "VISUAL" : typing ? "INSERT" : "NORMAL");
    put(mode, name);
    mode.dataset.mode = name;
    put(path, n.open ? `${n.open.project.path.replace(/^[A-Z]:\\Users\\[^\\]+/i, "~").replace(/\\/g, "/")}${n.open.branch ? `  ${n.open.branch}` : ""}` : "");
    put(side, picked && !working ? count(picked, "character") : working ? `${Math.max(0, Math.round((performance.now() - began) / 1000))} s` : speed ? `${Math.round(speed)} tokens/s` : "");
  }
  const clock = window.setInterval(() => { if (!document.hidden && host.now().open?.state !== "idle") status(); }, 1000);

  function follow(e: Heard, now: number) {
    if (e.type === "view") {
      [step, speed, began] = ["", 0, now];
      stopReading();
      put(echo, "");
      const n = host.now(), end = n.open?.items.findLast((i) => i.body.kind === "end")?.body;
      if (end?.kind === "end") speed = end.tokens_per_s;
      const said = n.open?.items.findLast((i) => i.body.kind === "assistant")?.body;
      if (said?.kind === "assistant") show(said.text, true);
      wipe();
      look();
      settle();
    } else if (e.type === "item") {
      const b = e.item.body;
      if (b.kind === "user") {
        [began, words] = [now, 0];
        show(b.text, true);
        if (fx.scan && !mind.still) requestAnimationFrame(() => { const el = document.querySelector(`[data-item="${e.item.id}"] .words`); if (el && !gone) { stopReading(); reading = read([el], 1500, false, () => { mind.scanned(); status(); wake(); }); wake(); } else mind.scanned(); });
        else mind.scanned();
      } else if (b.kind === "assistant") { words = b.text.split(/\s+/).length; show(b.text); }
      else if (b.kind === "tool" || b.kind === "check") {
        const [name, t] = b.kind === "check" ? ["run_command", b.command] : [b.name, b.target];
        show(`${t} ${b.output}`);
        const lines = b.kind === "tool" && b.added + b.removed ? `  +${b.added} −${b.removed}` : "";
        put(echo, `${ECHO[name] ?? ":"}${short(t, 70)}${lines}${b.state === "failed" ? "  failed" : b.state === "blocked" ? "  refused" : ""}`);
        if (b.state === "blocked") step = t;
      } else if (b.kind === "end") speed = b.tokens_per_s;
    } else if (e.type === "delta") {
      words += e.text.split(/\s+/).length - 1;
      stopReading();
      show(feed + e.text);
    } else if (e.type === "output") show(feed + e.text);
    else if (e.type === "guard" && e.event.layer === "network") step = e.event.target;
    else if (e.type === "job") { job = e.text; if (job) show(`${feed} ${job}`); }
  }

  function stopReading() {
    reading?.stop();
    reading = null;
    mind.along = false;
  }

  /** A band of loose characters passes over a page that was just opened. It is gone after a third of a second. */
  function wipe() {
    if (!fx.reveal || mind.still || !stage.clientWidth) return;
    const cols = Math.ceil(stage.clientWidth / 7), band = make("div", "eye-wipe");
    band.textContent = Array.from({ length: Math.ceil(stage.clientHeight / 20) }, () => Array.from({ length: cols }, () => (Math.random() < 0.34 ? NOISE[Math.floor(Math.random() * NOISE.length)] : " ")).join("")).join("\n");
    band.addEventListener("animationend", () => band.remove());
    stage.append(band);
  }

  // ---------------------------------------------------------------- what you do
  const feel = (f: Parameters<Mind["feel"]>[0]) => { mind.feel(f, performance.now()); if (mind.mood !== "gone" || f === "type" || f === "poke" || f === "return") wake(f === "poke"); };
  const within = (e: PointerEvent, near: number) => { const s = stage.getBoundingClientRect(), x = e.clientX - s.x - at.x, y = e.clientY - s.y - at.y; return !!eye && x > -near && y > -near && x < eye.width + near && y < eye.height + near; };
  addEventListener("pointermove", (e) => { pointer = { x: e.clientX, y: e.clientY, w: 0, h: 0 }; feel(within(e, 40) ? "near" : "move"); }, quiet);
  addEventListener("pointerdown", (e) => { if (mind.along) { stopReading(); wake(); } if (within(e, 0)) feel("poke"); }, quiet);
  addEventListener("wheel", () => { if (mind.along) stopReading(); feel("scroll"); }, quiet);
  addEventListener("keydown", (e) => { if (e.key === "Escape" && mind.along) { stopReading(); wake(); } }, quiet);
  document.addEventListener("input", (e) => (e.target as Element).matches(".composer textarea") && (feel("type"), status()), quiet);
  for (const n of ["focusin", "focusout"]) document.addEventListener(n, () => setTimeout(status), quiet);
  document.addEventListener("selectionchange", () => { if (document.getSelection()?.isCollapsed === false && !document.activeElement?.matches("textarea, input")) feel("select"); status(); }, quiet);
  let left = 0;
  addEventListener("blur", () => (left = performance.now()), quiet);
  addEventListener("focus", () => performance.now() - left > 20_000 && feel("return"), quiet);
  document.addEventListener("visibilitychange", () => wake(true), quiet);
  still.addEventListener("change", () => apply(fx), quiet);
  new MutationObserver((_, o) => (gone ? o.disconnect() : settle())).observe(root, { attributeFilter: ["data-theme"] });

  // ---------------------------------------------------------------- switches
  function apply(next: C.Effects) {
    fx = next;
    Object.assign(mind, { still: fx.calm || still.matches, lively: fx.idle, scans: fx.scan && !fx.calm && !still.matches });
    root.toggleAttribute("data-eye-theme", fx.theme);
    root.toggleAttribute("data-eye-line", fx.line);
    root.toggleAttribute("data-eye-decode", fx.reveal && !mind.still);
    line.hidden = !fx.line;
    eye = null;
    status();
    settle();
    wake();
  }
  host.on((e) => {
    if (gone) return;
    const now = performance.now();
    mind.hear(e, now);
    follow(e, now);
    status();
    wake();
  });
  void Promise.allSettled(faces.map((f) => f.load())).then(() => !gone && (look(), apply(fx)));

  return {
    set: apply,
    replay(turn) {
      const all = turn.querySelectorAll(".prose");
      if (!all.length) return;
      stopReading();
      mind.along = true;
      reading = read([...all], 9000, true, () => { stopReading(); wake(); });
      feel("poke");
    },
    stop() {
      gone = true;
      over.abort();
      stopReading();
      cancelAnimationFrame(frame);
      clearTimeout(timer);
      clearInterval(clock);
      sizes.disconnect();
      faces.forEach((f) => document.fonts.delete(f));
      for (const a of ["data-eye-room", "data-eye-theme", "data-eye-line", "data-eye-decode", "data-eye-beat"]) root.removeAttribute(a);
      root.style.removeProperty("--eye-room");
      for (const e of [style, sight, mark, body, line]) e.remove();
      stage.querySelectorAll(".eye-wipe").forEach((e) => e.remove());
    },
  };
}

/** Moods in which it really follows something */
const SHOWN = new Set<MoodName>(["scan", "along", "writing", "drafting", "reading", "editing", "running", "reaching", "checking", "ask", "failed", "passed", "flinch", "refused", "operating", "fetching", "probing"]);
const SEEN = new Set<Look>(["words", "tail", "step", "ask", "box"]);
