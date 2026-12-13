// Optional extras: looks and companions that are installed separately and only loaded when they are switched on. The app
// is complete without them, and they can't break it: an extra draws behind the content and in a few places made for it,
// is told what really happens, and is stopped when it fails.
import type * as C from "@core";
import { createEffect, createMemo, createRoot, createSignal, on, onCleanup, onMount, untrack } from "solid-js";
import { jobWatch, on as hear, type Job } from "./api";
import { openMenu, type MenuItem } from "./parts/controls";
import { altered, app, forceMode, isOff, loose, saveSettings, toast, watch, type Page } from "./state";

/** Everything the core reports about the session on screen, after it was drawn. `view`: another page or session is
    shown. `job`: longer work outside of sessions, with how much of it is done. */
export type Heard =
  | C.UiEvent
  | { type: "view"; run: C.RunState; off: boolean; asked: boolean; empty: boolean }
  | { type: "job"; job: Job; state: "running" | "ok" | "failed" | "cancelled"; part: number; text: string };
/** What is really going on right now */
export type Now = { page: Page; open: C.SessionView | null; engine: C.EngineState; draft: { name: string; target: string; lines: number } | null; approvals: C.ApprovalRequest[] };
/** Places in the app that stay empty without an extra: behind the text of a message box, the theme button beside its
    other switches, and the same choice in the settings */
export type Place = "field" | "theme" | "themes";
export type Host = {
  /** Behind all content, as large as the window */
  stage: HTMLElement;
  /** Above everything, for what is too thin to cover it. Neither of them takes a click */
  over: HTMLElement;
  now: () => Now;
  on: (f: (e: Heard) => void) => void;
  /** Keeps a change of its own switches */
  save: (c: Partial<C.Effects>) => void;
  /** Whether its colours are light or dark; null: as it is set in the app */
  mode: (m: "light" | "dark" | null) => void;
  menu: (at: { x: number; y: number }, items: MenuItem[]) => void;
};
export type Extra = {
  set: (fx: C.Effects) => void;
  /** Puts something into a place. Returns how to take it away again */
  fill: (place: Place, el: HTMLElement) => (() => void) | void;
  /** Reads a turn again with you, or all of them. Once more: stops */
  replay: (turn: Element | null) => void;
  /** Opens the choice of colours */
  pick: () => void;
  stop: () => void;
};

/** The running extra, if any */
export const [extra, setExtra] = createSignal<Extra | null>(null);
/** Bumped after installing or removing, to look again */
export const [shelf, setShelf] = createSignal(0);

const load = (): Promise<{ start: (host: Host, fx: C.Effects) => Extra }> =>
  import.meta.env.DEV ? import("../../../../packages/eye/src/index.ts") : import(/* @vite-ignore */ new URL(`/extra/eye/js/index.js?${shelf()}`, location.href).href);

/** What the extra hears with, and where it draws */
let listener: ((e: Heard) => void) | null = null, behind: HTMLElement, above: HTMLElement;
const places = new Map<HTMLElement, { name: Place; undo?: (() => void) | void }>();
const fill = (el: HTMLElement) => { const x = untrack(extra), p = places.get(el); if (x && p) safely(() => { p.undo = x.fill(p.name, el); }); };

/** Offers an element to the extra for as long as it is on the page. */
export const place = (name: Place) => (el: HTMLElement) => {
  places.set(el, { name });
  onMount(() => fill(el));
  onCleanup(() => { const p = places.get(el); places.delete(el); try { p?.undo?.(); } catch (e) { console.error(e); } });
};

/** Takes the extra away, whatever state it is in: it hears nothing more, and all it put on the page lies in its places. */
function drop(x: Extra | null) {
  setExtra((listener = null));
  for (const [el, p] of places) { try { p.undo?.(); } catch (e) { console.error(e); } p.undo = undefined; el.replaceChildren(); }
  try { x?.stop(); } catch (e) { console.error(e); }
  behind?.replaceChildren();
  above?.replaceChildren();
  forceMode(null);
}

/** Runs something of the extra. If it fails, the extra is gone and everything else goes on. */
function safely(f: () => void) {
  try {
    f();
  } catch (e) {
    console.error(e);
    drop(extra());
    toast("The eye stopped because of an error. Everything else works as before.", { bad: true });
  }
}

// The same for what fails in its own timers and listeners: those errors end up here, and name the files they came through
addEventListener("error", (e) => extra() && /\/(extra|packages)\/eye\//.test(`${e.filename} ${e.error?.stack}`) && safely(() => { throw e.error; }));

const mine = (e: C.UiEvent) => {
  const id = app.open?.meta.id;
  return e.type === "engine" || id === ("meta" in e ? e.meta.id : "item" in e && typeof e.item === "object" ? e.item.session : "request" in e ? e.request.session : "event" in e ? e.event.session : "session" in e ? e.session : "id" in e ? e.id : undefined);
};

/** An extra knows refusals on and off, and is told what is really so: a model that came without them is like one with
    refusals switched off, and a switch that has nothing to switch is none… */
const told = (e: C.UiEvent): C.UiEvent => {
  if (e.type !== "session") return e;
  const off = isOff(e.meta) || !!altered();
  return off === (e.meta.mode.kind === "unrestricted") ? e : { ...e, meta: { ...e.meta, mode: off ? { kind: "unrestricted", strength: 1 } : { kind: "original" } } };
};
/** …and newer jobs look like the ones they resemble. */
const like = (j: Job): Job => (j === "import_ready" ? "build_profile" : j === "test_model" ? "compare" : j);

/** The two layers of the window; called once, when they exist. */
export function layers(stage: HTMLElement, over: HTMLElement) {
  [behind, above] = [stage, over];
  const tell = (e: Heard) => listener && safely(() => listener!(e));
  const asked = () => app.approvals.some((r) => r.session === app.open?.meta.id);
  const view = () => tell({ type: "view", run: app.open?.state ?? "idle", off: loose(), asked: asked(), empty: !app.open?.items.length });
  const host: Host = {
    stage, over, mode: forceMode, menu: openMenu,
    now: () => untrack(() => ({ page: app.page, open: app.open, engine: app.engine, draft: app.draft, approvals: app.approvals })),
    on: (f) => (listener = f),
    save: (c) => void saveSettings({ effects: { ...app.settings.effects, ...c } }),
  };
  watch((e) => mine(e) && tell(told(e)));
  let job: Job = "compare";
  jobWatch.tell = (j, state) => tell({ type: "job", job: (job = like(j)), state, part: 0, text: "" });
  hear("progress", (p) => tell({ type: "job", job, state: "running", part: p.total ? p.done / p.total : 0, text: p.total ? `${(p.done / 1e9).toFixed(2)} of ${(p.total / 1e9).toFixed(2)} GB` : "" }));
  hear("studio", (p) => tell({ type: "job", job, state: "running", part: (p.at + p.done / Math.max(1, p.total)) / p.steps.length, text: p.steps[p.at] ?? "" }));
  createRoot(() => {
    let turn = 0;
    const wants = createMemo(() => !!app.settings.effects?.on); // a memo: another switch of it is no reason to start anew
    createEffect(on([wants, shelf], ([wanted]) => {
      const mine = ++turn, old = untrack(extra);
      if (old) drop(old);
      if (wanted) void load().then((m) => { if (mine === turn) safely(() => { setExtra(m.start(host, { ...app.settings.effects })); for (const el of places.keys()) fill(el); view(); }); }, () => {}); // not installed: nothing is missing
    }));
    const switches = createMemo(() => JSON.stringify(app.settings.effects));
    createEffect(on(switches, () => untrack(() => extra() && safely(() => extra()!.set({ ...app.settings.effects }))), { defer: true }));
    // after the new page is on screen
    createEffect(on([() => app.page, () => app.open?.meta.id], () => requestAnimationFrame(view), { defer: true }));
  });
}
