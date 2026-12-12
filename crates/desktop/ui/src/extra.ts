// Optional extras: looks and companions that are installed separately and only loaded when they are switched on. The app
// is complete without them, and they can't break it: an extra draws behind the content, is told what really happens, and
// is stopped when it fails.
import type * as C from "@core";
import { createEffect, createMemo, createRoot, createSignal, on, untrack } from "solid-js";
import { jobWatch, on as hear, type Job } from "./api";
import { app, isOff, toast, watch, type Page } from "./state";

/** Everything the core reports about the session on screen, after it was drawn. `view`: another page or session is
    shown. `job`: longer work outside of sessions, with how much of it is done. */
export type Heard =
  | C.UiEvent
  | { type: "view"; run: C.RunState; off: boolean; asked: boolean; empty: boolean }
  | { type: "job"; job: Job; state: "running" | "ok" | "failed" | "cancelled"; part: number; text: string };
/** What is really going on right now */
export type Now = { page: Page; open: C.SessionView | null; engine: C.EngineState; draft: { name: string; target: string; lines: number } | null; approvals: C.ApprovalRequest[] };
export type Host = { stage: HTMLElement; now: () => Now; on: (f: (e: Heard) => void) => void };
export type Extra = { set: (fx: C.Effects) => void; /** Reads a finished turn again, with you */ replay: (turn: Element) => void; stop: () => void };

/** The running extra, if any */
export const [extra, setExtra] = createSignal<Extra | null>(null);
/** Bumped after installing or removing, to look again */
export const [shelf, setShelf] = createSignal(0);

const load = (): Promise<{ start: (host: Host, fx: C.Effects) => Extra }> =>
  import.meta.env.DEV ? import("../../../../packages/eye/src/index.ts") : import(/* @vite-ignore */ new URL(`/extra/eye/js/index.js?${shelf()}`, location.href).href);

/** What the extra hears with, and the place where it draws */
let listener: ((e: Heard) => void) | null = null, place: HTMLElement | undefined;

/** Takes the extra away, whatever state it is in: it hears nothing more, and all it put on the page lies in its place. */
function drop(x: Extra | null) {
  setExtra((listener = null));
  try { x?.stop(); } catch (e) { console.error(e); }
  place?.replaceChildren();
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

/** The place behind the content of the main frame; called once, when it exists. */
export function stage(el: HTMLElement) {
  place = el;
  const tell = (e: Heard) => listener && safely(() => listener!(e));
  const asked = () => app.approvals.some((r) => r.session === app.open?.meta.id);
  const view = () => tell({ type: "view", run: app.open?.state ?? "idle", off: isOff(app.open?.meta), asked: asked(), empty: !app.open?.items.length });
  const host: Host = { stage: el, now: () => untrack(() => ({ page: app.page, open: app.open, engine: app.engine, draft: app.draft, approvals: app.approvals })), on: (f) => (listener = f) };
  watch((e) => mine(e) && tell(e));
  let job: Job = "compare";
  jobWatch.tell = (j, state) => tell({ type: "job", job: (job = j), state, part: 0, text: "" });
  hear("progress", (p) => tell({ type: "job", job, state: "running", part: p.total ? p.done / p.total : 0, text: p.total ? `${(p.done / 1e9).toFixed(2)} of ${(p.total / 1e9).toFixed(2)} GB` : "" }));
  hear("studio", (p) => tell({ type: "job", job: "build_profile", state: "running", part: p.done / Math.max(1, p.total), text: p.stage }));
  createRoot(() => {
    let turn = 0;
    createEffect(on([() => !!app.settings.effects?.on, shelf], ([wanted]) => {
      const mine = ++turn, old = untrack(extra);
      if (old) drop(old);
      if (wanted) void load().then((m) => { if (mine === turn) safely(() => { setExtra(m.start(host, { ...app.settings.effects })); view(); }); }, () => {}); // not installed: nothing is missing
    }));
    const switches = createMemo(() => JSON.stringify(app.settings.effects));
    createEffect(on(switches, () => untrack(() => extra() && safely(() => extra()!.set({ ...app.settings.effects }))), { defer: true }));
    // after the new page is on screen
    createEffect(on([() => app.page, () => app.open?.meta.id], () => requestAnimationFrame(view), { defer: true }));
  });
}
