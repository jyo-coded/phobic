import type * as C from "@core";
import { createMemo, createSignal, For, Index, Match, Show, Switch } from "solid-js";
import { extra } from "../extra";
import { act, app, newSession, openSession, pickProject, set, setPalette, SIDE, toast, type Page } from "../state";
import { turning } from "./beat";
import { ago, ask, gb, Grip, IconButton, Menu, MenuButton, type MenuItem } from "./controls";
import { Icon, type IconName } from "./Icon";

export function sessionMenu(s: C.SessionMeta, rename: () => void): MenuItem[] {
  return [
    { label: "Rename", icon: "pencil", run: rename },
    { label: s.pinned ? "Unpin" : "Pin to the top", icon: "pin", run: () => void act("update_session", { id: s.id, pinned: !s.pinned }) },
    { label: s.archived ? "Move back to the list" : "Archive", icon: "archive", run: async () => {
      const was = s.archived; // `s` follows the core, so it may have changed by the time the call returns
      await act("update_session", { id: s.id, archived: !was });
      if (!was) toast("Archived.", { action: { label: "Undo", run: () => void act("update_session", { id: s.id, archived: false }) } });
    } },
    ...(extra() && app.settings.effects.eye && app.open?.meta.id === s.id && app.page === "session" ? [{ label: "Read it again with the eye", icon: "eye" as const, run: () => extra()!.replay(null) }] : []),
    "line",
    { label: "Delete", icon: "trash-2", bad: true, run: async () => {
      if ((await ask({ title: `Delete “${s.title || "Untitled"}”?`, text: "The conversation and the saved file versions for undoing are removed for good. The project's files stay as they are.", yes: "Delete", bad: true })) === "yes") void act("delete_session", { id: s.id });
    } },
  ];
}

function Entry(p: { s: C.SessionMeta }) {
  const [edit, setEdit] = createSignal(false);
  const [menu, setMenu] = createSignal<{ x: number; y: number } | null>(null);
  const [open, setOpen] = createSignal(false);
  const state = () => app.states[p.s.id] ?? "idle";
  const save = (t: string) => { setEdit(false); if (t.trim() && t.trim() !== p.s.title) void act("update_session", { id: p.s.id, title: t }); };
  return (
    <Show when={!edit()} fallback={
      <input class="field" value={p.s.title} aria-label="Title" ref={(el) => setTimeout(() => { el.focus(); el.select(); })} onBlur={(e) => save(e.currentTarget.value)}
        onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") setEdit(false); }} />
    }>
      <div class="entry" classList={{ on: app.page === "session" && (app.opening ?? app.open?.meta.id) === p.s.id, unread: app.unread[p.s.id], "menu-open": open() || !!menu() }}
        onContextMenu={(e) => { e.preventDefault(); setMenu({ x: e.clientX, y: e.clientY }); }}>
        <button style="display: contents" onClick={() => openSession(p.s.id)} onDblClick={() => setEdit(true)}>
          <span class="state">
            <Switch fallback={<Show when={p.s.pinned}><Icon name="pin" /></Show>}>
              <Match when={state() === "waiting"}><span class="dot need" role="img" aria-label="Waits for your answer" data-tip="Waits for your answer" /></Match>
              <Match when={state() !== "idle"}><span class="spin" ref={turning}><Icon name="loader-circle" /></span></Match>
              <Match when={app.unread[p.s.id]}><span class="dot ok" role="img" aria-label="Finished" data-tip="Finished" /></Match>
            </Switch>
          </span>
          <span class="cut" style="flex: 1" data-tip={p.s.title} data-cut>{p.s.title || "New session"}</span>
          <span class="when num">{p.s.turns ? ago(p.s.updated) : ""}</span>
        </button>
        <MenuButton class="icon" label="More" items={() => sessionMenu(p.s, () => setEdit(true))} onOpen={setOpen}><Icon name="ellipsis" small /></MenuButton>
        <Show when={menu()}>{(at) => <Menu at={at()} items={sessionMenu(p.s, () => setEdit(true))} onClose={() => setMenu(null)} />}</Show>
      </div>
    </Show>
  );
}

const [byTime, setByTime] = createSignal(localStorage.getItem("group") === "time");
const [archived, setArchived] = createSignal(false);
const [shut, setShut] = createSignal<string[]>(JSON.parse(localStorage.getItem("shut") ?? "[]"));
const flip = (k: string) => { setShut((s) => (s.includes(k) ? s.filter((x) => x !== k) : [...s, k])); localStorage.setItem("shut", JSON.stringify(shut())); };

type Group = { key: string; name: string; project?: C.Project; list: C.SessionMeta[] };

export function Sidebar() {
  const groups = createMemo<Group[]>(() => {
    const all = app.sessions.filter((s) => s.archived === archived() && (s.turns > 0 || s.id === app.open?.meta.id));
    const sort = (l: C.SessionMeta[]) => [...l].sort((a, b) => b.updated - a.updated);
    const pinned: Group[] = all.some((s) => s.pinned) ? [{ key: "pinned", name: "Pinned", list: sort(all.filter((s) => s.pinned)) }] : [];
    const rest = all.filter((s) => !s.pinned);
    if (!byTime()) return [...pinned, ...app.projects.map((p) => ({ key: `p${p.id}`, name: p.name, project: p, list: sort(rest.filter((s) => s.project === p.id)) })).filter((g) => g.list.length || !archived())];
    const day = new Date().setHours(0, 0, 0, 0);
    const spans: [string, number][] = [["Today", day], ["Yesterday", day - 86_400_000], ["Last 7 days", day - 7 * 86_400_000], ["Last 30 days", day - 30 * 86_400_000], ["Older", 0]];
    let end = Infinity;
    return [...pinned, ...spans.map(([name, from]) => { const list = sort(rest.filter((s) => s.updated >= from && s.updated < end)); end = from; return { key: name, name, list }; }).filter((g) => g.list.length)];
  });
  const go = (page: Page) => set({ page, sideOver: false });
  const Nav = (p: { page: Page; icon: IconName; text: string }) => (
    <button class="line" classList={{ on: app.page === p.page }} onClick={() => go(p.page)}>
      <Icon name={p.icon} />{p.text}
      <Show when={p.page === "protection" && app.sandbox && !app.sandbox.enforced}><span class="dot need" role="img" style="margin-left: auto" aria-label="Commands don't run in the sandbox yet" data-tip="Commands don't run in the sandbox yet" /></Show>
    </button>
  );
  const projectMenu = (p: C.Project): MenuItem[] => [
    { label: "New session", icon: "plus", run: () => void newSession(p.id) },
    { label: "Show in Explorer", icon: "folder-open", disabled: !p.exists, run: () => void act("reveal", { project: p.id, path: "." }) },
    { label: p.pinned ? "Unpin" : "Pin to the top", icon: "pin", run: () => void act("update_project", { project: { ...p, pinned: !p.pinned } }) },
    "line",
    { label: "Remove from the list", icon: "x", bad: true, run: async () => {
      if ((await ask({ title: `Remove ${p.name} from the list?`, text: "Its sessions are deleted. The folder and its files are not touched.", yes: "Remove", bad: true })) !== "yes") return;
      if ((await act("remove_project", { id: p.id })) !== undefined || true) set("projects", (l) => l.filter((x) => x.id !== p.id));
    } },
  ];
  return (
    <nav class="side" aria-label="Sessions">
      <div class="top" data-tauri-drag-region>
        <span class="name" data-tauri-drag-region>Local Coding Agent</span>
        <IconButton icon="panel-left" label="Hide the sidebar (Ctrl+B)" onClick={toggleSide} />
      </div>
      <div class="start">
        <button class="line" onClick={() => newSession()}><Icon name="plus" />New session<kbd>Ctrl N</kbd></button>
        <button class="line" onClick={() => setPalette(true)}><Icon name="search" />Search<kbd>Ctrl K</kbd></button>
      </div>
      <div class="list">
        <div class="group" style="margin-top: 2px">
          <header>
            <span style="flex: 1">{archived() ? "Archived" : "Sessions"}</span>
            <MenuButton class="icon small" label="Group and filter" items={() => [
              { label: "By project", icon: "folder", on: !byTime(), run: () => { setByTime(false); localStorage.setItem("group", "project"); } },
              { label: "By time", icon: "clock", on: byTime(), run: () => { setByTime(true); localStorage.setItem("group", "time"); } },
              "line",
              { label: archived() ? "Show current sessions" : "Show archived", icon: "archive", run: () => setArchived(!archived()) },
            ]}><Icon name="ellipsis" small /></MenuButton>
            <IconButton icon="folder-open" small label="Open a project folder" onClick={() => pickProject()} />
          </header>
        </div>
        <Index each={groups()}>
          {(g) => (
            <section class="group" classList={{ shut: shut().includes(g().key) }}>
              <header>
                <button class="folder" aria-expanded={!shut().includes(g().key)} onClick={() => flip(g().key)} data-tip={g().project?.path}>
                  <Icon name="chevron-down" small class="chev" /><span class="cut">{g().name}</span>
                </button>
                <Show when={g().project}>
                  {(p) => (
                    <>
                      <MenuButton class="icon" label={`More for ${p().name}`} items={() => projectMenu(p())}><Icon name="ellipsis" small /></MenuButton>
                      <IconButton icon="plus" small label={`New session in ${p().name}`} disabled={!p().exists} onClick={() => newSession(p().id)} />
                    </>
                  )}
                </Show>
              </header>
              <Show when={!shut().includes(g().key)}>
                <For each={g().list}>{(s) => <Entry s={s} />}</For>
                <Show when={g().project && !g().project!.exists}><div class="none">This folder was moved or deleted.</div></Show>
              </Show>
            </section>
          )}
        </Index>
        <Show when={archived() && !groups().length}><div class="none">Nothing is archived.</div></Show>
      </div>
      <div class="foot">
        <Nav page="protection" icon="shield" text="Protection" />
        <Nav page="studio" icon="flask-conical" text="Studio" />
        <Nav page="models" icon="box" text="Models" />
        <Nav page="settings" icon="settings" text="Settings" />
        <Engine />
      </div>
    </nav>
  );
}

const places: Record<C.Placement, string> = { gpu: "on the GPU", experts: "on GPU and RAM", split: "on GPU and RAM", cpu: "on the CPU" };

function Engine() {
  const e = () => app.engine;
  const line = () => {
    const s = e();
    if (s.state === "ready") return s.external ? "Your own engine" : `Loaded ${places[s.placement]}`;
    if (s.state === "loading") return "Loading…";
    if (s.state === "failed") return "Could not be loaded";
    return "Asleep, the GPU is free";
  };
  const size = () => app.status?.model_name ?? (app.settings.engine_url ? "External engine" : "No model yet");
  return (
    <div class="engine" data-tip={e().state === "ready" ? (e() as any).note : e().state === "failed" ? (e() as any).error : undefined}>
      <span class="dot" classList={{ ok: e().state === "ready", bad: e().state === "failed", need: e().state === "loading" }} />
      <div class="what"><div class="cut">{size()}</div><div class="cut">{line()}</div></div>
      <Show when={e().state === "ready"}><IconButton icon="moon" small label="Unload the model and free the GPU" onClick={() => act("unload")} /></Show>
      <Show when={(e().state === "off" || e().state === "failed") && app.status?.ready}><IconButton icon="power" small label="Load the model now" onClick={() => act("wake")} /></Show>
    </div>
  );
}

/** Between the sidebar and the rest */
export const SideGrip = () => (
  <Grip label="Width of the sidebar" way={1} value={app.sideWidth} usual={SIDE.usual} min={SIDE.min} max={() => Math.min(SIDE.max, innerWidth * 0.45)}
    onChange={(px, done) => { set("sideWidth", px); if (done) localStorage.setItem("side-width", String(px)); }} />
);

export function toggleSide() {
  if (innerWidth <= 860) return set("sideOver", !app.sideOver);
  set("side", !app.side);
  localStorage.setItem("side", app.side ? "yes" : "no");
}

export { gb };
