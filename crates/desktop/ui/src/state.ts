// What the interface knows, and everything that changes it. The Rust core is the source of truth; this mirrors it from
// events and never guesses.
import type * as C from "@core";
import { batch, createSignal } from "solid-js";
import { createStore, produce, reconcile } from "solid-js/store";
import { call, inApp, on, type CallArgs, type CallName, type CallResult, type Progress } from "./api";

export type Page = "session" | "protection" | "studio" | "models" | "settings" | "setup";
export type PanelTab = "changes" | "activity" | "details";
export type Toast = { id: number; text: string; bad?: boolean; action?: { label: string; run: () => void } };

type State = {
  loaded: boolean;
  page: Page;
  status: C.Status | null;
  settings: C.Settings;
  sandbox: C.SandboxStatus | null;
  engine: C.EngineState;
  projects: C.Project[];
  sessions: C.SessionMeta[];
  states: Record<string, C.RunState>;
  unread: Record<string, boolean>;
  approvals: C.ApprovalRequest[];
  /** The session on screen */
  open: C.SessionView | null;
  opening: string | null;
  /** The tool call being written in the session on screen */
  draft: { name: string; target: string; lines: number } | null;
  panel: PanelTab | null;
  /** Newest guard decisions of the session on screen */
  events: C.GuardEvent[];
  downloads: Record<string, Progress>;
  toasts: Toast[];
  side: boolean;
  sideOver: boolean;
  /** Width of the sidebar in pixels, as you dragged it */
  sideWidth: number;
};
export const SIDE = { usual: 268, min: 208, max: 440 };

export const [app, set] = createStore<State>({
  loaded: false,
  page: "session",
  status: null,
  settings: {} as C.Settings,
  sandbox: null,
  engine: { state: "off" },
  projects: [],
  sessions: [],
  states: {},
  unread: {},
  approvals: [],
  open: null,
  opening: null,
  draft: null,
  panel: null,
  events: [],
  downloads: {},
  toasts: [],
  side: localStorage.getItem("side") !== "no",
  sideOver: false,
  sideWidth: Number(localStorage.getItem("side-width")) || SIDE.usual,
});

/** Bumped when something outside the box puts text into it (an idea, an edited message). */
export const [insert, setInsert] = createSignal<{ text: string; n: number }>({ text: "", n: 0 });
export const fill = (text: string) => setInsert((i) => ({ text, n: i.n + 1 }));
export const [palette, setPalette] = createSignal(false);
/** The part of the settings on screen */
export const [part, setPart] = createSignal<"general" | "look" | "engine">("general");
export const openLook = () => { setPart("look"); set("page", "settings"); };
/** Transcript entry to scroll to after a session opened */
export const [goto, setGoto] = createSignal<number | null>(null);

// -------------------------------------------------------------------- messages

let toastId = 0;
export function toast(text: string, more: Partial<Toast> = {}) {
  const id = ++toastId;
  set("toasts", (t) => [...t.slice(-3), { id, text, ...more }]);
  setTimeout(() => dismiss(id), more.bad || more.action ? 9000 : 4000);
}
export const dismiss = (id: number) => set("toasts", (t) => t.filter((x) => x.id !== id));

/** Calls the core and shows a failure as a message. Resolves to undefined then. */
export async function act<K extends CallName>(name: K, args?: CallArgs<K>): Promise<CallResult<K> | undefined> {
  try {
    return await call(name, args);
  } catch (e) {
    toast(String(e), { bad: true });
    return undefined;
  }
}

// -------------------------------------------------------------------- loading

export async function refresh() {
  const o = await act("overview");
  if (!o) return;
  batch(() => {
    set({ status: o.status, settings: o.settings, sandbox: o.sandbox, engine: o.engine, approvals: o.approvals, loaded: true });
    set("projects", reconcile(o.projects, { key: "id" }));
    set("sessions", reconcile(o.sessions, { key: "id" }));
    set("states", reconcile(Object.fromEntries(o.states)));
  });
}

export async function openSession(id: string, item?: number) {
  set({ page: "session", opening: id, sideOver: false });
  const v = await act("view", { id });
  if (app.opening !== id) return; // another one was chosen meanwhile
  if (!v) return set("opening", null);
  show(v);
  setGoto(item ?? null);
  set("events", (await act("events", { id, before: null })) ?? []);
}

function show(v: C.SessionView) {
  batch(() => {
    set({ open: v, opening: null, draft: null, events: [], page: "session" });
    set("unread", v.meta.id, false);
  });
  localStorage.setItem("last", v.meta.id);
}

/** A new session in this project; an untouched one is reused, so empty sessions don't pile up. */
export async function newSession(project?: number) {
  const p = project ?? app.open?.project.id ?? app.projects.find((p) => p.exists)?.id;
  if (p === undefined) return pickProject();
  const blank = app.sessions.find((s) => s.project === p && s.turns === 0 && !s.archived);
  if (blank) return openSession(blank.id);
  set({ sideOver: false });
  const v = await act("create_session", { project: p });
  if (v) show(v);
}

export async function pickProject(path: string | null = null) {
  const p = await act("open_project", { path });
  if (p) await newSession(p.id);
}

/** Goes on in another folder; without one you are asked for it. A session belongs to its folder, with everything that can
    be undone there. So one that has begun stays as it is and a new one starts. What you typed and chose in a session that
    hasn't begun comes along. */
export async function switchFolder(project?: number) {
  const from = app.open, p = project ?? (await act("open_project", { path: null }))?.id;
  if (p === undefined || p === from?.project.id) return;
  const { id, turns, permission, mode } = { ...from?.meta };
  await newSession(p);
  const to = app.open;
  if (!id || turns || !to || to.project.id !== p) return;
  if (to.meta.permission !== permission) await act("set_permission", { id: to.meta.id, permission: permission! });
  const off = mode!.kind === "unrestricted";
  if (JSON.stringify(to.meta.mode) !== JSON.stringify(mode) && (!off || app.status?.profile)) await act("set_mode", { id: to.meta.id, off, strength: mode!.kind === "unrestricted" ? mode!.strength : null });
  const typed = localStorage.getItem(`draft:${id}`), there = localStorage.getItem(`draft:${to.meta.id}`);
  if (!typed) return;
  localStorage.removeItem(`draft:${id}`);
  fill(there ? `${there}\n\n${typed}` : typed); // something was left there before: nothing you wrote gets lost
}

export async function saveSettings(change: Partial<C.Settings>) {
  const before = { ...app.settings };
  set("settings", change);
  if ((await act("save_settings", { settings: { ...app.settings } })) === undefined && change !== before) await restatus();
}

/** The status depends on some settings (model, engine address), and on which model another engine turns out to have. */
async function restatus() {
  const o = await act("overview");
  if (o) set({ status: o.status, settings: o.settings, sandbox: o.sandbox });
}

// -------------------------------------------------------------------- events from the core

on("progress", (p) => set("downloads", p.what, p));

/** Told about every event from the core after the interface has drawn it (for optional extras). */
const watchers = new Set<(e: C.UiEvent) => void>();
export const watch = (f: (e: C.UiEvent) => void) => void watchers.add(f);

on("core", (e) => {
  heard(e);
  for (const f of watchers) f(e);
});

function heard(e: C.UiEvent) {
  const open = app.open;
  switch (e.type) {
    case "session": {
      batch(() => {
        const i = app.sessions.findIndex((s) => s.id === e.meta.id);
        if (i < 0) set("sessions", (s) => [e.meta, ...s]);
        else set("sessions", i, reconcile(e.meta));
        set("states", e.meta.id, e.state);
        if (open?.meta.id === e.meta.id) {
          set("open", "meta", reconcile(e.meta));
          set("open", { state: e.state, queued: e.queued });
          if (e.state !== "working") set("draft", null);
        }
      });
      break;
    }
    case "session_gone":
      batch(() => {
        set("sessions", (s) => s.filter((x) => x.id !== e.id));
        if (open?.meta.id === e.id) set({ open: null, draft: null });
      });
      break;
    case "session_reset":
      if (open?.meta.id === e.id) void openSession(e.id);
      break;
    case "project":
      set(
        "projects",
        produce((all) => {
          const i = all.findIndex((p) => p.id === e.project.id);
          if (i < 0) all.unshift(e.project);
          else all[i] = e.project;
        }),
      );
      if (open?.project.id === e.project.id) set("open", "project", e.project);
      break;
    case "item": {
      if (open?.meta.id !== e.item.session) break;
      const i = lastIndex(open.items, e.item.id);
      batch(() => {
        if (i < 0) set("open", "items", open.items.length, e.item);
        else set("open", "items", i, reconcile(e.item));
        set("draft", null);
      });
      break;
    }
    case "delta":
    case "output": {
      if (open?.meta.id !== e.session) break;
      const i = lastIndex(open.items, e.item);
      if (i >= 0) set("open", "items", i, "body", e.type === "delta" ? ("text" as any) : ("output" as any), (t: string) => (t + e.text).slice(-400_000));
      break;
    }
    case "draft":
      if (open?.meta.id === e.session) set("draft", { name: e.name, target: e.target, lines: e.lines });
      break;
    case "approval":
      set("approvals", (a) => [...a.filter((x) => x.id !== e.request.id), e.request]);
      break;
    case "approval_closed":
      set("approvals", (a) => a.filter((x) => x.id !== e.id));
      break;
    case "guard":
      if (open && e.event.session === open.meta.id)
        set("events", (l) => {
          const i = l.findIndex((x) => x.id === e.event.id);
          return i < 0 ? [e.event, ...l].slice(0, 400) : l.with(i, e.event);
        });
      break;
    case "engine":
      set("engine", reconcile(e.engine));
      if (e.engine.state === "ready" && e.engine.external) void restatus();
      break;
    case "changes":
      if (open?.meta.id === e.session) void call("changes", { id: e.session }).then((c) => app.open?.meta.id === e.session && set("open", "changes", reconcile(c, { key: "path" })));
      break;
    case "finished":
      if (open?.meta.id !== e.session || app.page !== "session" || !document.hasFocus()) set("unread", e.session, true);
      break;
  }
}

let seen = Date.now();
window.addEventListener("focus", () => {
  if (app.open && app.page === "session") set("unread", app.open.meta.id, false);
  // the command line works on the same history: look for what it added while this window was away
  if (app.loaded && app.page !== "setup" && Date.now() - seen > 15_000) void refresh();
  seen = Date.now();
});

/** New entries are at the end, so look there first. */
function lastIndex(items: C.Item[], id: number): number {
  for (let i = items.length - 1; i >= 0; i--) if (items[i].id === id) return i;
  return -1;
}

// -------------------------------------------------------------------- the original of a model that was altered

/** Asked for on the models page: for which model, and what was found (null: still looking) */
export const [original, setOriginal] = createSignal<{ id: string; found: C.Original | null } | null>(null);
export async function showOriginal(id: string) {
  set("page", "models");
  setOriginal({ id, found: null });
  const found = await act("find_original", { id });
  if (original()?.id === id) setOriginal(found ? { id, found } : null);
}

// -------------------------------------------------------------------- appearance

const dark = matchMedia("(prefers-color-scheme: dark)");
let forced: "light" | "dark" | null = null;
/** Light or dark because the colours of an extra are; null: as it is set */
export const forceMode = (m: typeof forced) => { if (m !== forced) { forced = m; applyTheme(); } };
export function applyTheme() {
  const t = forced ?? app.settings.theme;
  const now = t === "light" || t === "dark" ? t : dark.matches ? "dark" : "light";
  document.documentElement.dataset.theme = now;
  if (inApp)
    void import("@tauri-apps/api/window").then((w) => w.getCurrentWindow().setTheme(t === "light" || t === "dark" ? t : null));
}
dark.addEventListener("change", applyTheme);

/** Refusals are switched off in this session. A session remembers that, but without an abliteration file for the model in use (another one was chosen, or the file was removed) nothing is switched, and then it isn't said either. */
export const isOff = (m?: C.SessionMeta | null) => m?.mode.kind === "unrestricted" && !!app.status?.profile;
/** The model came without (most of) its refusals: there is nothing to switch, and the guard is as strict as with refusals off */
export const altered = () => app.status?.altered ?? null;
/** Nothing refuses in the session on screen, for one reason or the other */
export const loose = () => isOff(app.open?.meta) || !!altered();
/** What the refusal switch really is at: the colour of the eye. The same rule as `Stance::of` in the core */
export const stance = (): C.Stance => {
  const m = app.open?.meta.mode, r = app.status?.profile?.recommended, known = !!app.status?.model_installed && !app.settings.engine_url.trim();
  if (known && m?.kind === "unrestricted" && r !== undefined) return m.strength > r + 0.001 ? "stronger" : "off";
  return altered() ? "off" : known ? "on" : "unknown";
};
export const busy = () => !!app.open && app.open.state !== "idle";
