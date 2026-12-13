import type * as C from "@core";
import { createMemo, createResource, createSignal, For, Match, onCleanup, onMount, Show, Switch, type Component, type JSX } from "solid-js";
import { inApp, on } from "./api";
import { Composer } from "./parts/Composer";
import { ago, Dialogs, IconButton, MenuButton } from "./parts/controls";
import { Icon, type IconName } from "./parts/Icon";
import { Panel } from "./parts/Panel";
import { sessionMenu, Sidebar, SideGrip, toggleSide } from "./parts/Sidebar";
import { Transcript } from "./parts/Transcript";
import { extra, layers } from "./extra";
import { act, altered, app, busy, fill, isOff, newSession, openLook, openSession, palette, pickProject, saveSettings, set, setPalette, type Page } from "./state";

// Pages are loaded when they are first opened. There is no Suspense in this app on purpose: whenever any part inside it
// loads something (the colours of a code block, a diff), it takes everything off the page and puts it back, and the
// scroll position, the selection and the focus are gone.
const pages: Partial<Record<Page, () => Promise<Component>>> = {
  protection: () => import("./pages/Protection").then((m) => m.Protection),
  studio: () => import("./pages/Studio").then((m) => m.Studio),
  models: () => import("./pages/Models").then((m) => m.Models),
  settings: () => import("./pages/Settings").then((m) => m.Settings),
  setup: () => import("./pages/Setup").then((m) => m.Setup),
};

function Loaded() {
  const [page] = createResource(() => app.page, (p) => pages[p]?.());
  return <Show when={page()} keyed fallback={<div class="page" />}>{(Page) => <Page />}</Show>;
}

const win = () => import("@tauri-apps/api/window").then((w) => w.getCurrentWindow());

function Controls() {
  const [max, setMax] = createSignal(false);
  const [over, setOver] = createSignal(false);
  onMount(() => {
    if (!inApp) return;
    on("maximize-hover", setOver);
    void win().then(async (w) => { setMax(await w.isMaximized()); void w.onResized(async () => setMax(await w.isMaximized())); });
  });
  return (
    <div class="controls">
      <button aria-label="Minimize" onClick={() => win().then((w) => w.minimize())}><svg viewBox="0 0 10 10"><path d="M0 5.5h10" /></svg></button>
      {/* a native window lies over this button so that Windows offers its snap layouts (src/snap.rs) */}
      <button aria-label={max() ? "Restore" : "Maximize"} classList={{ on: over() }} onClick={() => win().then((w) => w.toggleMaximize())}>
        <svg viewBox="0 0 10 10"><Show when={max()} fallback={<rect x=".5" y=".5" width="9" height="9" rx="1.2" />}><rect x=".5" y="2.5" width="7" height="7" rx="1.2" /><path d="M2.6 2.4V1.7A1.2 1.2 0 0 1 3.8.5h4.5a1.2 1.2 0 0 1 1.2 1.2v4.5a1.2 1.2 0 0 1-1.2 1.2h-.7" /></Show></svg>
      </button>
      <button class="close" aria-label="Close" onClick={() => win().then((w) => w.close())}><svg viewBox="0 0 10 10"><path d="m.5.5 9 9M9.5.5l-9 9" /></svg></button>
    </div>
  );
}

const titles: Record<Page, string> = { session: "", protection: "Protection", studio: "Studio", models: "Models", settings: "Settings", setup: "Welcome" };

function Bar() {
  const [edit, setEdit] = createSignal(false);
  const s = () => (app.page === "session" ? app.open : null);
  const part = () => { const m = s()!.meta; return m.context_limit ? Math.min(1, m.context_used / m.context_limit) : 0; };
  const save = (t: string) => { setEdit(false); if (t.trim() && t.trim() !== s()!.meta.title) void act("update_session", { id: s()!.meta.id, title: t }); };
  const flip = (p: "changes" | "activity" | "details") => set("panel", app.panel === p ? null : p);
  return (
    <header class="bar" data-tauri-drag-region>
      <Show when={!app.side || innerWidth <= 860}><IconButton icon="panel-left" label="Show the sidebar (Ctrl+B)" onClick={toggleSide} /></Show>
      <Show when={s()} fallback={<span class="title" data-tauri-drag-region>{titles[app.page]}</span>}>
        {(v) => (
          <>
            <Show when={!edit()} fallback={<input class="title" value={v().meta.title} aria-label="Title" ref={(el) => setTimeout(() => { el.focus(); el.select(); })} onBlur={(e) => save(e.currentTarget.value)} onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") setEdit(false); }} />}>
              <button class="title cut" data-tip="Rename" onClick={() => setEdit(true)}>{v().meta.title || "New session"}</button>
            </Show>
            <button class="chip hide-narrow" data-tip={v().project.path} onClick={() => act("reveal", { project: v().project.id, path: "." })}><Icon name="folder" small /><span class="cut">{v().project.name}</span></button>
            <Show when={v().branch}><span class="chip hide-narrow"><Icon name="git-branch" small />{v().branch}</span></Show>
          </>
        )}
      </Show>
      <div class="grow" data-tauri-drag-region />
      <Show when={s()}>
        {(v) => (
          <>
            <Show when={v().meta.added + v().meta.removed > 0}>
              <button class="chip num" classList={{ on: app.panel === "changes" }} data-tip="Changes" onClick={() => flip("changes")}><span class="plus">+{v().meta.added}</span><span class="minus">−{v().meta.removed}</span></button>
            </Show>
            <button class="chip hide-narrow" classList={{ on: app.panel === "activity" }} data-tip={v().uncontained === null ? "The sandbox holds commands. Show what the guard decided." : "Commands are checked but not held. Show what the guard decided."} onClick={() => flip("activity")}><Icon name={v().uncontained === null ? "shield-check" : "shield-alert"} small class={v().uncontained === null ? "" : "warn"} /></button>
            <button class="chip num" classList={{ on: app.panel === "details" }} data-tip={v().meta.context_limit ? `Context: ${v().meta.context_used.toLocaleString()} of ${v().meta.context_limit.toLocaleString()} tokens` : "Session details"} onClick={() => flip("details")}>
              <span class="meter" classList={{ high: part() > 0.6, full: part() > 0.85 }}><i style={{ "--part": Math.max(part(), 0.02) }} /></span><span class="hide-narrow">{Math.round(part() * 100)}%</span>
            </button>
            <MenuButton class="icon" label="More" items={() => sessionMenu(v().meta, () => setEdit(true))}><Icon name="ellipsis" /></MenuButton>
            <IconButton icon="panel-right" label="Show or hide the panel (Ctrl+J)" on={!!app.panel} onClick={() => set("panel", app.panel ? null : "changes")} />
          </>
        )}
      </Show>
      <Show when={inApp}><Controls /></Show>
    </header>
  );
}

const ideas: [IconName, string, string][] = [
  ["text-search", "Explain how this project is put together", "Explain how this project is put together: the main parts, how they work together, and where to start reading."],
  ["list-checks", "Run the tests and fix what fails", "Run the tests. If any fail, find the cause and fix it, then run them again."],
  ["circle-alert", "Look for bugs", "Look through the code for real bugs: wrong results, crashes, missing checks. Explain each one with the file and line. Don't change anything yet."],
];

function Hello() {
  const v = () => app.open!;
  return (
    <div class="scroll">
      <div class="column hello">
        <h1>{v().project.name}</h1>
        <p>{isOff(v().meta) ? "Refusals are off for this session. " : altered() ? "This model came without its refusals. " : ""}{v().uncontained === null ? "The agent works in this folder only. You can undo everything it changes." : "The agent works in this folder and you can undo what it changes. Programs it starts are checked, but don't run in the sandbox yet."}</p>
        <div class="ideas"><For each={ideas}>{([icon, label, text]) => <button onClick={() => fill(text)}><Icon name={icon} />{label}</button>}</For></div>
      </div>
    </div>
  );
}

function Session() {
  let scroller: HTMLDivElement | undefined;
  const [away, setAway] = createSignal(false);
  const [drop, setDrop] = createSignal(false);
  return (
    <div class="session" classList={{ dropping: drop() }} onDragOver={(e) => { e.preventDefault(); setDrop(true); }} onDragLeave={() => setDrop(false)} onDrop={(e) => { e.preventDefault(); setDrop(false); }}>
      <Show when={app.open!.items.length} fallback={<Hello />}><Transcript scroller={(el) => (scroller = el)} onAway={setAway} /></Show>
      <Composer away={away() && app.open!.items.length > 0} onJump={() => scroller?.scrollTo({ top: scroller.scrollHeight, behavior: "smooth" })} />
    </div>
  );
}

function NoSession() {
  return (
    <div class="page" style="display: grid; place-content: center">
      <Show when={app.loaded && !app.opening}>
        <div class="hello" style="min-height: 0">
          <h1>{app.projects.length ? "Pick up where you left off" : "Open a project to begin"}</h1>
          <p>{app.projects.length ? "Choose a session on the left, or start a new one." : "Choose a folder with code in it, or an empty one to start something new."}</p>
          <div style="display: flex; gap: 8px; margin-top: 20px">
            <Show when={app.projects.length}><button class="btn main" onClick={() => newSession()}>New session</button></Show>
            <button class="btn" classList={{ main: !app.projects.length }} onClick={() => pickProject()}><Icon name="folder-open" small />Open a folder</button>
          </div>
        </div>
      </Show>
    </div>
  );
}

type Hit = { icon: IconName; label: string; snip?: JSX.Element; where?: string; run: () => void };

/** Search in all sessions, and every command by name. */
function Palette() {
  const [words, setWords] = createSignal("");
  const [found, setFound] = createSignal<C.Hit[]>([]);
  const [at, setAt] = createSignal(0);
  let input!: HTMLInputElement, n = 0;
  onMount(() => input.focus());
  const commands: Hit[] = [
    { icon: "plus", label: "New session", where: "Ctrl N", run: () => void newSession() },
    { icon: "folder-open", label: "Open a project folder", where: "Ctrl O", run: () => void pickProject() },
    { icon: "shield", label: "Protection", run: () => set("page", "protection") },
    { icon: "flask-conical", label: "Studio", run: () => set("page", "studio") },
    { icon: "box", label: "Models", run: () => set("page", "models") },
    { icon: "settings", label: "Settings", where: "Ctrl ,", run: () => set("page", "settings") },
    { icon: "moon", label: "Unload the model and free the GPU", run: () => void act("unload") },
    ...(extra()
      ? [{ icon: "palette", label: "Theme: change the colours", run: () => extra()!.pick() }, { icon: "eye", label: "Turn the eye and its look off", run: () => void saveSettings({ effects: { ...app.settings.effects, on: false } }) }] as Hit[]
      : [{ icon: "eye", label: "The eye and the terminal look", run: () => openLook() } as Hit]),
  ];
  const mark = (t: string) => t.split("\u0001").map((piece, i) => { if (!i) return piece; const [hot, rest] = piece.split("\u0002"); return <><b>{hot}</b>{rest}</>; });
  const groups = createMemo<[string, Hit[]][]>(() => {
    const w = words().trim().toLowerCase();
    const c = commands.filter((x) => x.label.toLowerCase().includes(w));
    if (!w) return [["Recent sessions", app.sessions.filter((s) => s.turns && !s.archived).slice(0, 6).map((s) => ({ icon: "message-square", label: s.title, where: ago(s.updated), run: () => void openSession(s.id) }))], ["Go to", c]];
    const hits: [string, Hit[]] = ["Sessions", found().map((h) => ({ icon: h.item ? "text-search" : "message-square", label: h.title || "Untitled", snip: h.item ? mark(h.snippet.replace(/\s+/g, " ")) : undefined, where: `${h.project}, ${ago(h.at)}`, run: () => void openSession(h.session, h.item || undefined) }))];
    return c.some((x) => x.label.toLowerCase().startsWith(w)) ? [["Go to", c], hits] : [hits, ["Go to", c]]; // a command typed by its name comes first
  });
  const flat = () => groups().flatMap(([, l]) => l);
  const typed = async (t: string) => {
    setWords(t);
    setAt(0);
    const mine = ++n;
    const r = t.trim() ? await act("search", { words: t }) : [];
    if (mine === n) setFound(r ?? []);
  };
  const close = () => setPalette(false);
  const keys = (e: KeyboardEvent) => {
    if (e.key === "Escape") close();
    else if (e.key === "ArrowDown" || e.key === "ArrowUp") setAt((i) => (i + (e.key === "ArrowDown" ? 1 : -1) + flat().length) % Math.max(1, flat().length));
    else if (e.key === "Enter") { const h = flat()[at()]; if (h) { close(); h.run(); } }
    else return;
    e.preventDefault();
    e.stopPropagation();
    queueMicrotask(() => document.querySelector(".palette button.at")?.scrollIntoView({ block: "nearest" }));
  };
  return (
    <div class="veil" onPointerDown={(e) => e.target === e.currentTarget && close()}>
      <div class="palette" role="dialog" aria-label="Search" onKeyDown={keys}>
        <input ref={input} placeholder="Search sessions, or go to…" aria-label="Search" onInput={(e) => void typed(e.currentTarget.value)} />
        <div class="hits">
          <For each={groups().filter(([, l]) => l.length)} fallback={<div class="empty">Nothing found.</div>}>
            {([name, list]) => (
              <>
                <div class="label">{name}</div>
                <For each={list}>
                  {(h) => (
                    <button classList={{ at: flat()[at()] === h }} onPointerMove={() => setAt(flat().indexOf(h))} onClick={() => { close(); h.run(); }}>
                      <Icon name={h.icon} small /><span class="cut" style="max-width: 46%; flex: none">{h.label}</span>
                      <Show when={h.snip}><span class="snip cut">{h.snip}</span></Show>
                      <Show when={h.where}><span class="where">{h.where}</span></Show>
                    </button>
                  )}
                </For>
              </>
            )}
          </For>
        </div>
      </div>
    </div>
  );
}

export function App() {
  const keys = (e: KeyboardEvent) => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
    const k = e.key.toLowerCase();
    if (k === "k") setPalette(!palette());
    else if (k === "n") void newSession();
    else if (k === "o") void pickProject();
    else if (k === "b") toggleSide();
    else if (k === "j" && app.open) set("panel", app.panel ? null : "changes");
    else if (k === ",") set("page", "settings");
    else return;
    e.preventDefault();
  };
  let stage!: HTMLDivElement, over!: HTMLDivElement;
  onMount(() => { addEventListener("keydown", keys); layers(stage, over); });
  onCleanup(() => removeEventListener("keydown", keys));
  return (
    <>
      <div class="window" style={{ "--side": `${app.sideWidth}px` }} classList={{ "no-side": !app.side || app.page === "setup", "side-over": app.sideOver }} onPointerDown={(e) => app.sideOver && !(e.target as HTMLElement).closest(".side, .bar") && set("sideOver", false)}>
        <div class="stage" ref={stage} aria-hidden="true" />
        <Sidebar />
        <Show when={app.side && app.page !== "setup"}><SideGrip /></Show>
        <div class="right">
          <Bar />
          <main class="sheet">
            <Switch>
              <Match when={app.page !== "session"}><Loaded /></Match>
              <Match when={app.open}><Session /><Show when={app.panel}><Panel /></Show></Match>
              <Match when={!app.open}><NoSession /></Match>
            </Switch>
          </main>
        </div>
      </div>
      <Show when={palette()}><Palette /></Show>
      <Dialogs />
      <div class="over" ref={over} aria-hidden="true" />
    </>
  );
}

export { busy };
