// The panel beside a session: what changed, what the guard decided, and where things stand.
import type * as C from "@core";
import { createResource, createSignal, For, Match, onCleanup, Show, Switch } from "solid-js";
import { call } from "../api";
import { act, app, busy, set, toast, type PanelTab } from "../state";
import { ago, ask, bytes, gb, IconButton, many, Toggle } from "./controls";
import { DiffView } from "./Diff";
import { Icon } from "./Icon";
import { verbOf } from "./Transcript";

const tabs: [PanelTab, string][] = [["changes", "Changes"], ["activity", "Activity"], ["details", "Details"]];

export function Panel() {
  let el!: HTMLElement;
  const [drag, setDrag] = createSignal(false);
  const width = (px: number) => el.style.setProperty("--panel", `${Math.max(320, Math.min(px, innerWidth - 560))}px`);
  return (
    <aside class="panel" ref={el} style={{ "--panel": localStorage.getItem("panel") ?? "430px" }} aria-label="Session panel">
      <div class="grip" classList={{ on: drag() }}
        onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); setDrag(true); }}
        onPointerMove={(e) => drag() && width(el.getBoundingClientRect().right - e.clientX)}
        onPointerUp={() => { setDrag(false); localStorage.setItem("panel", el.style.getPropertyValue("--panel")); }} />
      <header role="tablist">
        <For each={tabs}>{([t, name]) => <button class="tab" role="tab" aria-selected={app.panel === t} classList={{ on: app.panel === t }} onClick={() => set("panel", t)}>{name}</button>}</For>
        <span style="flex: 1" />
        <IconButton icon="x" small label="Close the panel" onClick={() => set("panel", null)} />
      </header>
      <div class="inside">
        <Switch>
          <Match when={app.panel === "changes"}><Changes /></Match>
          <Match when={app.panel === "activity"}><Activity events={app.events} /></Match>
          <Match when={app.panel === "details"}><Details /></Match>
        </Switch>
      </div>
    </aside>
  );
}

// -------------------------------------------------------------------- changes

async function restore(paths: string[] | null, undo: boolean) {
  const id = app.open!.meta.id;
  let r = await act("undo", { id, paths, undo, force: false });
  if (r?.conflicts.length) {
    const a = await ask({ title: "Changed since", text: `${r.conflicts.join(", ")}\n\nYou or another program edited this after the agent did. Going ahead would overwrite that.`, yes: "Overwrite", bad: true });
    if (a === "yes") r = await act("undo", { id, paths: r.conflicts, undo, force: true });
  }
  if (r?.files.length) toast(`${undo ? "Undone" : "Restored"}: ${many(r.files.length, "file")}.`);
}

function Changed(p: { c: C.FileChange; start: boolean }) {
  const [open, setOpen] = createSignal(p.start);
  const [diff] = createResource(() => open() && `${p.c.ids.join()}`, () => call("diff", { id: app.open!.meta.id, ids: p.c.ids }).catch(() => null));
  const name = () => p.c.path.split("/").pop()!;
  const where = () => p.c.path.slice(0, -name().length).replace(/\/$/, "");
  return (
    <div class="changed" classList={{ undone: p.c.undone }}>
      <div class="row">
        <button style="display: contents" aria-expanded={open()} onClick={() => setOpen(!open())}>
          <Icon name={p.c.status === "created" ? "file-plus" : p.c.status === "deleted" ? "file-x" : "file-pen"} small />
          <span class="name cut">{name()}</span><span class="where cut" style="flex: 1">{p.c.undone ? "undone" : where()}</span>
          <span class="num"><span class="plus">+{p.c.added}</span> <span class="minus">−{p.c.removed}</span></span>
        </button>
        <IconButton small icon="folder-open" label="Show in Explorer" disabled={p.c.status === "deleted" || p.c.undone} onClick={() => act("reveal", { project: app.open!.project.id, path: p.c.path })} />
        <IconButton small icon={p.c.undone ? "redo-2" : "undo-2"} label={p.c.undone ? "Bring this change back" : "Undo this file"} disabled={busy()} onClick={() => restore([p.c.path], !p.c.undone)} />
      </div>
      <Show when={open()}><Show when={diff()} fallback={<div class="bone" style="height: 80px; margin: 4px 0 12px" />}>{(d) => <DiffView diff={d()} head={null} />}</Show></Show>
    </div>
  );
}

function Changes() {
  const all = () => app.open!.changes;
  const live = () => all().filter((c) => !c.undone);
  const sum = (k: "added" | "removed") => live().reduce((n, c) => n + c[k], 0);
  return (
    <Show when={all().length} fallback={<div class="empty">Files the agent changes appear here, with a way back for each of them.</div>}>
      <div style="display: flex; align-items: center; gap: 8px; min-height: 30px; margin-bottom: 6px">
        <span style="flex: 1" class="num">{many(live().length, "file")} <span class="plus">+{sum("added")}</span> <span class="minus">−{sum("removed")}</span></span>
        <Show when={live().length} fallback={<button class="btn small" disabled={busy()} onClick={() => restore(null, false)}><Icon name="redo-2" small />Bring all back</button>}>
          <button class="btn small" disabled={busy()} onClick={() => restore(null, true)}><Icon name="undo-2" small />Undo all</button>
        </Show>
      </div>
      <For each={all()}>{(c) => <Changed c={c} start={all().length === 1} />}</For>
      <Show when={app.open!.partial_undo}><p class="dim" style="margin-top: 14px">This project is very large. Changes made by commands are only tracked for part of it; changes the agent makes itself are always here.</p></Show>
    </Show>
  );
}

// -------------------------------------------------------------------- activity

export function EventLine(p: { e: C.GuardEvent }) {
  const what = () => (p.e.layer === "network" ? "Connection" : verbOf(p.e.action)[1]);
  const how = () => {
    const word = p.e.verdict === "allow" ? "Allowed" : p.e.verdict === "deny" ? "Refused" : "Waiting";
    const traffic = p.e.sent + p.e.received > 0 ? ` ${bytes(p.e.sent)} sent, ${bytes(p.e.received)} received.` : "";
    return `${word}${p.e.decided_by === "you" ? " by you" : ""}. ${p.e.reason}${traffic}`;
  };
  return (
    <div class={`event ${p.e.verdict}`} classList={{ you: p.e.decided_by === "you" }}>
      <Icon name={p.e.verdict === "deny" ? "x" : p.e.layer === "network" ? "network" : verbOf(p.e.action)[0]} small />
      <div class="t selectable" title={p.e.target}>{what()} {p.e.target}</div>
      <time>{ago(p.e.at)}</time>
      <div class="r">{how()}</div>
    </div>
  );
}

export function Activity(p: { events: C.GuardEvent[] }) {
  return (
    <Show when={p.events.length} fallback={<div class="empty">Every file, command and connection the guard checks is listed here.</div>}>
      <For each={p.events}>{(e) => <EventLine e={e} />}</For>
    </Show>
  );
}

// -------------------------------------------------------------------- details

const places: Record<C.Placement, string> = { gpu: "Everything on the GPU", experts: "Experts partly in RAM", split: "Layers split between GPU and RAM", cpu: "On the CPU" };

function Details() {
  const s = () => app.open!;
  const limit = () => s().meta.context_limit || (app.engine.state === "ready" ? app.engine.context : 0);
  const part = () => (limit() ? Math.min(1, s().meta.context_used / limit()) : 0);
  const [usage, { refetch }] = createResource(() => call("usage", {}).catch(() => null));
  const timer = setInterval(() => document.hasFocus() && refetch(), 4000);
  onCleanup(() => clearInterval(timer));
  const settings = (c: Partial<C.ProjectSettings>) => act("update_project", { project: { ...s().project, settings: { ...s().project.settings, ...c } } });
  return (
    <div class="facts">
      <section>
        <h4>Context</h4>
        <div class="big-meter"><i style={{ "--part": part() }} /></div>
        <p class="dim">{limit() ? `${s().meta.context_used.toLocaleString()} of ${limit().toLocaleString()} tokens. Older parts are condensed on their own when it fills up.` : "Measured once the model has read this session."}</p>
        <Show when={part() > 0.15}><button class="btn small" style="margin-top: 9px" disabled={busy()} onClick={() => act("condense", { id: s().meta.id })}><Icon name="fold-vertical" small />Condense now</button></Show>
      </section>
      <section>
        <h4>Project</h4>
        <dl>
          <dt>Folder</dt><dd class="selectable">{s().project.path}</dd>
          <Show when={s().branch}><dt>Branch</dt><dd>{s().branch}</dd></Show>
          <dt>Commands</dt><dd>{s().uncontained === null ? "Held in the sandbox by Windows" : `Checked, not held. ${s().uncontained}`}</dd>
        </dl>
        <label class="dim" for="check" style="display: block; margin: 14px 0 5px">Command that shows whether the project works</label>
        <input id="check" class="field mono" placeholder={s().check ? `${s().check} (detected)` : "None detected"} value={s().project.settings.check_command} onChange={(e) => settings({ check_command: e.currentTarget.value.trim() })} />
        <div class="set" style="border: 0; padding-bottom: 0">
          <div class="about"><div>Reach programs on this computer</div><p>Test servers and databases. Off: the sandbox closes them off.</p></div>
          <Toggle on={s().project.settings.allow_local} label="Reach programs on this computer" onChange={(on) => settings({ allow_local: on })} />
        </div>
      </section>
      <section>
        <h4>Model</h4>
        <Show when={app.engine.state === "ready" && app.engine} fallback={<p class="dim">Not loaded. It loads when you start typing.</p>}>
          {(e) => <dl><dt>Name</dt><dd>{e().model}</dd><dt>Runs</dt><dd>{places[e().placement]}</dd><dt>Loaded in</dt><dd>{e().seconds.toFixed(1)} s</dd></dl>}
        </Show>
        <Show when={usage()}>{(u) => <p class="dim num" style="margin-top: 9px">Memory: {u().app_mb} MB for this app{u().engine_mb ? `, ${gb(u().engine_mb)} for the engine` : ""}.</p>}</Show>
      </section>
    </div>
  );
}
