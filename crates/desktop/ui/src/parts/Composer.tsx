// The message box: what you type, the files you mention, how much the agent may do, and the refusal switch.
import type * as C from "@core";
import { createEffect, createSignal, For, on, onCleanup, onMount, Show } from "solid-js";
import { extra, place } from "../extra";
import { act, altered, app, busy, insert, isOff, loose, newSession, set, showOriginal, switchFolder, toast } from "../state";
import { IconButton, Menu, MenuButton, type MenuItem } from "./controls";
import { DiffView } from "./Diff";
import { Icon, type IconName } from "./Icon";
import { verbOf } from "./Transcript";

export const permissions: [C.Permission, string, string, IconName][] = [
  ["auto", "Work freely", "Edits files and runs commands in the project without asking.", "zap"],
  ["ask", "Ask first", "Shows every change and command before it happens.", "hand"],
  ["plan", "Plan only", "Looks at the code and plans. Changes and runs nothing.", "map"],
];

/** A question from the guard, above the message box. */
function Approval(p: { r: C.ApprovalRequest }) {
  const [no, setNo] = createSignal(false);
  const [note, setNote] = createSignal("");
  let box!: HTMLDivElement;
  const say = (answer: C.Answer) => act("answer", { id: p.r.id, answer });
  const title = () => {
    if (p.r.layer === "network") return `Let the command connect to ${p.r.host ?? p.r.target}?`;
    const t: Record<string, string> = { run_command: "Run this command?", write_file: `Write ${p.r.target}?`, edit_file: `Change ${p.r.target}?`, read_file: `Read ${p.r.target}?`, fetch_url: "Open this address?" };
    return t[p.r.action] ?? `${verbOf(p.r.action)[3]} ${p.r.target}?`;
  };
  const scope = () => {
    const s = p.r.scope;
    if (!s) return null;
    return s === "edits" ? "Allow all edits in this session" : `Allow ${s.slice(8).replace(/\+$/, "")} in this session`;
  };
  const key = (e: KeyboardEvent) => {
    if (document.querySelector(".veil, .menu") || (e.target as HTMLElement).closest?.("input, textarea")) return;
    if (e.key === "Enter" && !no()) void say({ kind: "once" });
    else if (e.key === "Escape") setNo(true);
    else return;
    e.preventDefault();
  };
  onMount(() => { addEventListener("keydown", key); box.focus({ preventScroll: true }); });
  onCleanup(() => removeEventListener("keydown", key));
  return (
    <div class="ask" ref={box} tabindex="-1" role="alertdialog" aria-label={title()}>
      <div class="top">
        <h3><Icon name={p.r.layer === "network" ? "network" : verbOf(p.r.action)[0]} small />{title()}</h3>
        <div class="why">{p.r.reason}</div>
        <Show when={!p.r.diff && (p.r.action === "run_command" || p.r.action === "fetch_url")}><div class="what selectable">{p.r.target}</div></Show>
      </div>
      <Show when={p.r.diff}>{(d) => <DiffView diff={d()} />}</Show>
      <Show when={!no()} fallback={
        <div class="row">
          <input class="field" placeholder="What should it do instead? (optional)" value={note()} ref={(el) => setTimeout(() => el.focus())}
            onInput={(e) => setNote(e.currentTarget.value)}
            onKeyDown={(e) => { if (e.key === "Enter") void say({ kind: "deny", note: note() }); if (e.key === "Escape") { e.stopPropagation(); setNo(false); box.focus(); } }} />
          <button class="btn" onClick={() => say({ kind: "deny", note: note() })}>Send no</button>
        </div>
      }>
        <div class="row">
          <button class="btn main" onClick={() => say({ kind: "once" })}>Allow</button>
          <Show when={scope()}><button class="btn" onClick={() => say({ kind: "session" })}>{scope()}</button></Show>
          <Show when={p.r.host}><button class="btn" onClick={() => say({ kind: "host" })}>Always allow this site</button></Show>
          <button class="btn quiet" onClick={() => setNo(true)}>No…</button>
          <span style="flex: 1" /><span class="dim hide-narrow"><kbd>Enter</kbd> allow <kbd>Esc</kbd> no</span>
        </div>
      </Show>
    </div>
  );
}

/** The refusal switch and its strength. For a model that came without its refusals it says so instead. */
function Refusals() {
  const meta = () => app.open!.meta;
  const profile = () => app.status?.profile;
  const strength = () => (meta().mode.kind === "unrestricted" ? (meta().mode as any).strength as number : null);
  const turn = (off: boolean, s: number | null = null) => act("set_mode", { id: meta().id, off, strength: s });
  const items = (): MenuItem[] => {
    const pr = profile(), a = altered(), outside = !!app.settings.engine_url;
    if (!pr && a)
      return [
        { title: a.about },
        ...(outside ? [] : [
          ...(a.declared ? [{ label: "Get the original", more: a.original ?? "Looks up what it was made from.", icon: "download", run: () => showOriginal(app.status!.model!) }] : []),
          { label: "Test how often it refuses", icon: "flask-conical", run: () => set("page", "studio") },
        ] as MenuItem[]),
      ];
    if (!pr)
      return [
        { title: outside ? "An external engine is connected. The switch needs the built-in one." : "The switch needs an abliteration file, and this model has none yet." },
        ...(outside ? [] : [{ label: "Build or get one in the Studio", icon: "flask-conical", run: () => set("page", "studio") }] as MenuItem[]),
      ];
    return [
      { label: "Refusals on", more: a ? "The model as you downloaded it." : "The model as its makers released it.", icon: "lock", on: !isOff(meta()), run: () => turn(false) },
      { label: "Refusals off", more: "Answers directly. The protection stays on.", icon: "lock-open", on: strength() === pr.recommended, run: () => turn(true) },
      ...(pr.strong !== pr.recommended ? [{ label: "Off, stronger", more: "For when it still declines. A little less precise.", icon: "lock-open" as const, on: strength() === pr.strong, run: () => turn(true, pr.strong) }] : []),
      "line",
      { label: "Compare and tune in the Studio", icon: "flask-conical", run: () => set("page", "studio") },
    ];
  };
  return (
    <MenuButton class={`chip ${loose() ? "off" : ""}`} label="Refusals" items={items} up>
      <Icon name={loose() ? "lock-open" : "lock"} small />
      <span>{isOff(meta()) ? "Refusals off" : altered()?.label ?? "Refusals on"}</span>
    </MenuButton>
  );
}

/** The folder this session works in, and the way to another one. */
function Folder() {
  const here = () => app.open!.project;
  const items = (): MenuItem[] => [
    ...(app.open!.meta.turns ? [{ title: "This session stays in its folder. Another folder starts a new one." }] : []),
    ...[here(), ...app.projects.filter((p) => p.id !== here().id && p.exists).slice(0, 7)].map((p) => ({ label: p.name, more: p.path, icon: "folder" as IconName, on: p.id === here().id, run: () => void switchFolder(p.id) })),
    "line",
    { label: "Open another folder…", icon: "folder-open", run: () => void switchFolder() },
  ];
  return (
    <MenuButton class="chip where" label="Folder" tip={`Folder: ${here().path}`} items={items} up>
      <Icon name="folder" small /><span class="cut hide-narrow">{here().name}</span>
    </MenuButton>
  );
}

export function Composer(p: { away: boolean; onJump: () => void }) {
  let el!: HTMLTextAreaElement, dock!: HTMLDivElement;
  const [text, setText] = createSignal("");
  const [files, setFiles] = createSignal<string[]>([]);
  const [hits, setHits] = createSignal<string[]>([]);
  const [word, setWord] = createSignal<{ from: number; to: number; kind: "@" | "/"; text: string } | null>(null);
  const [at, setAt] = createSignal(0);
  const id = () => app.open!.meta.id;
  const request = () => app.approvals.find((r) => r.session === id());

  const fit = () => { el.style.height = "auto"; el.style.height = `${el.scrollHeight}px`; };
  const put = (t: string) => { setText(t); el.value = t; fit(); };

  // each session keeps its unfinished message
  createEffect(on(id, (now, before) => {
    if (before) localStorage.setItem(`draft:${before}`, text());
    put(localStorage.getItem(`draft:${now}`) ?? "");
    setFiles([]);
    setWord(null);
    if (!request()) el.focus({ preventScroll: true });
  }));
  createEffect(on(insert, (i) => { if (i.n) { put(i.text); el.focus(); } }, { defer: true }));
  onCleanup(() => app.open && localStorage.setItem(`draft:${id()}`, text()));
  // the conversation ends above the box, however tall it is right now
  onMount(() => {
    const size = new ResizeObserver(() => dock.closest<HTMLElement>(".session")?.style.setProperty("--dock", `${dock.offsetHeight}px`));
    size.observe(dock);
    onCleanup(() => size.disconnect());
  });

  // -------------------------------------------------- commands and mentions
  const commands = (): { name: string; what: string; run: () => void }[] => [
    { name: "new", what: "Start a new session in this project", run: () => void newSession() },
    { name: "undo", what: "Undo everything this session changed", run: async () => {
      const r = await act("undo", { id: id(), paths: null, undo: true, force: false });
      if (r) toast(r.files.length ? `Undone: ${r.files.join(", ")}` : r.conflicts.length ? `Changed since, left alone: ${r.conflicts.join(", ")}` : "There is nothing to undo.");
    } },
    { name: "condense", what: "Make room: keep a short record of the conversation so far", run: () => void act("condense", { id: id() }) },
    { name: "plan", what: "Plan only", run: () => void act("set_permission", { id: id(), permission: "plan" }) },
    { name: "ask", what: "Ask before every change and command", run: () => void act("set_permission", { id: id(), permission: "ask" }) },
    { name: "free", what: "Work freely in the project", run: () => void act("set_permission", { id: id(), permission: "auto" }) },
    { name: "changes", what: "Show what changed", run: () => set("panel", "changes") },
    { name: "activity", what: "Show what the guard decided", run: () => set("panel", "activity") },
    ...(extra() ? [{ name: "theme", what: "Change the colours", run: () => extra()!.pick() }] : []),
  ];
  const matching = () => { const w = word(); return w?.kind === "/" ? commands().filter((c) => c.name.startsWith(w.text.toLowerCase())) : []; };
  const count = () => (word()?.kind === "/" ? matching().length : hits().length);

  let asked = 0;
  const look = async () => {
    const before = el.value.slice(0, el.selectionStart);
    const m = before.match(/(?:^|\s)@([^\s@]*)$/) ?? before.match(/^\/([a-z]*)$/i);
    if (!m) return setWord(null);
    const kind = m[0].trimStart()[0] as "@" | "/";
    setWord({ from: before.length - m[1].length - 1, to: before.length, kind, text: m[1] });
    setAt(0);
    if (kind === "@") {
      const n = ++asked;
      const found = await act("find_files", { project: app.open!.project.id, words: m[1] });
      if (n === asked) setHits(found ?? []);
    }
  };
  const choose = (i: number) => {
    const w = word();
    if (!w) return;
    if (w.kind === "/") { const c = matching()[i]; put(""); setWord(null); c?.run(); return; }
    const f = hits()[i];
    if (!f) return;
    put(el.value.slice(0, w.from) + el.value.slice(w.to));
    el.selectionStart = el.selectionEnd = w.from;
    setFiles((l) => (l.includes(f) ? l : [...l, f]));
    setWord(null);
    el.focus();
  };

  // -------------------------------------------------- sending
  let woken = 0;
  const typed = () => {
    setText(el.value);
    fit();
    void look();
    // the model is loaded while you type, so it is usually ready when you press Enter
    if (app.engine.state === "off" && el.value.length > 2 && Date.now() - woken > 20_000) { woken = Date.now(); void act("wake"); }
  };
  const send = async () => {
    const t = text().trim();
    if (!t) return;
    const list = files();
    put("");
    setFiles([]);
    localStorage.removeItem(`draft:${id()}`);
    p.onJump();
    if ((await act("send", { id: id(), text: t, files: list })) === undefined && !busy() && !app.open!.items.some((i) => i.body.kind === "user")) put(t);
  };
  const keys = (e: KeyboardEvent) => {
    if (e.isComposing) return;
    if (word() && count()) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") { e.preventDefault(); return setAt((i) => (i + (e.key === "ArrowDown" ? 1 : -1) + count()) % count()); }
      if (e.key === "Enter" || e.key === "Tab") { e.preventDefault(); return choose(at()); }
      if (e.key === "Escape") { e.stopPropagation(); return setWord(null); }
    }
    if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); void send(); }
    else if (e.key === "Escape" && busy()) void act("stop", { id: id() });
    else if (e.key === "Backspace" && !el.value && files().length) setFiles((l) => l.slice(0, -1));
  };
  const permission = () => permissions.find((x) => x[0] === app.open!.meta.permission)!;
  const hint = () => (busy() ? "Add something for the next step" : app.open!.meta.turns ? "Reply" : "What should it do?");

  return (
    <div class="dock">
      <div ref={dock}>
        <Show when={p.away}><button class="jump" aria-label="Go to the end" onClick={p.onJump}><Icon name="arrow-down" small /></button></Show>
        <Show when={app.open!.queued.length}>
          <div class="queue"><For each={app.open!.queued}>{(q) => <div><Icon name="clock" small /><span class="cut">{q}</span></div>}</For></div>
        </Show>
        <Show when={request()} keyed>{(r) => <Approval r={r} />}</Show>
        <div class="composer" classList={{ off: loose() }}>
          <div class="place" ref={place("field")} aria-hidden="true" />
          <Show when={files().length}>
            <div class="files">
              <For each={files()}>{(f) => <span class="file"><Icon name="file-text" small /><span class="cut">{f}</span><button aria-label={`Remove ${f}`} onClick={() => setFiles((l) => l.filter((x) => x !== f))}><Icon name="x" small /></button></span>}</For>
            </div>
          </Show>
          <textarea ref={el} rows="1" placeholder={hint()} aria-label="Message" spellcheck={false} onInput={typed} onKeyDown={keys} onBlur={() => setTimeout(() => setWord(null), 150)} />
          <div class="row">
            <IconButton icon="at-sign" small label="Mention a file" onClick={() => { const i = el.selectionStart; put(`${el.value.slice(0, i)}${i && !/\s$/.test(el.value.slice(0, i)) ? " " : ""}@${el.value.slice(i)}`); el.focus(); el.selectionStart = el.selectionEnd = el.value.indexOf("@", Math.max(0, i - 1)) + 1; void look(); }} />
            <Folder />
            <MenuButton class="chip" label="How much it may do" up items={() => permissions.map(([v, label, more, icon]) => ({ label, more, icon, on: app.open!.meta.permission === v, run: () => void act("set_permission", { id: id(), permission: v }) }))}>
              <Icon name={permission()[3]} small /><span>{permission()[1]}</span>
            </MenuButton>
            <Refusals />
            <span class="grow" />
            <div class="place" ref={place("theme")} />
            <Show when={busy()}>
              <button class="send stop" aria-label="Stop" data-tip="Stop (Esc)" onClick={() => act("stop", { id: id() })}><Icon name="square" /></button>
            </Show>
            <Show when={!busy() || text().trim()}>
              <button class="send" aria-label={busy() ? "Send for the next step" : "Send"} data-tip={busy() ? "Send for the next step" : "Send (Enter)"} disabled={!text().trim()} onClick={send}><Icon name="arrow-up" /></button>
            </Show>
          </div>
        </div>
        <Show when={word() && count()}>
          <Suggestions over={el} at={at()} items={word()!.kind === "/" ? matching().map((c) => ({ label: `/${c.name}`, more: c.what, icon: "corner-down-left" as IconName })) : hits().map((f) => ({ label: f.split("/").pop()!, more: f.includes("/") ? f.slice(0, f.lastIndexOf("/")) : "", icon: "file-text" as IconName }))} onChoose={choose} />
        </Show>
      </div>
    </div>
  );
}

/** The list above the box while you type @ or /. The text keeps the focus. */
function Suggestions(p: { over: HTMLElement; at: number; items: { label: string; more: string; icon: IconName }[]; onChoose: (i: number) => void }) {
  const r = p.over.closest(".composer")!.getBoundingClientRect();
  return (
    <div class="menu" style={{ left: `${r.left + 8}px`, bottom: `${innerHeight - r.top + 6}px`, "min-width": "300px", "--from": "bottom" }} role="listbox">
      <For each={p.items}>
        {(i, n) => (
          <button role="option" aria-selected={n() === p.at} classList={{ at: n() === p.at }} onPointerDown={(e) => { e.preventDefault(); p.onChoose(n()); }}>
            <Icon name={i.icon} small /><span>{i.label}</span><span class="dim cut">{i.more}</span>
          </button>
        )}
      </For>
    </div>
  );
}

export { Menu };
