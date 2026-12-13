// A session's transcript: what you said, what the agent did and what it answered.
import type * as C from "@core";
import { createEffect, createMemo, createResource, createSignal, For, Index, Match, on, onCleanup, onMount, Show, Switch, untrack, type JSX } from "solid-js";
import { call } from "../api";
import { extra } from "../extra";
import { act, app, busy, fill, goto, set, setGoto, toast } from "../state";
import { breathing } from "./beat";
import { ask, CopyButton, IconButton, many, Pulse, secs } from "./controls";
import { DiffView } from "./Diff";
import { Icon, type IconName } from "./Icon";
import { Growing, Markdown } from "./Markdown";

type Tool = Extract<C.ItemBody, { kind: "tool" }>;
type Check = Extract<C.ItemBody, { kind: "check" }>;

/** Icon, then the word for: happened, happening, and the action itself (asked for, refused, failed). */
const verbs: Record<string, [IconName, string, string, string]> = {
  read_file: ["file-text", "Read", "Reading", "Read"],
  write_file: ["file-plus", "Wrote", "Writing", "Write"],
  edit_file: ["file-pen", "Edited", "Editing", "Edit"],
  list_dir: ["folder", "Listed", "Listing", "List"],
  search: ["text-search", "Searched", "Searching", "Search"],
  run_command: ["terminal", "Ran", "Running", "Run"],
  fetch_url: ["globe", "Opened", "Opening", "Open"],
};
export const verbOf = (name: string) => verbs[name] ?? (["play", name, name, name] as [IconName, string, string, string]);

/** One line of work that can be unfolded. Opened on its own while it runs, it folds away again when all went well. */
function Act(p: { icon: IconName; verb: string; target?: string; note?: JSX.Element; state: string; body?: () => JSX.Element; start?: boolean }) {
  const [open, setOpen] = createSignal(!!p.start);
  let touched = !p.start;
  createEffect(on(() => p.start, (s) => !s && !touched && p.state !== "failed" && setOpen(false), { defer: true }));
  const head = () => (
    <>
      <Icon name={p.icon} small class="mark" />
      <span class="verb" ref={(el) => createEffect(() => p.state === "running" && onCleanup(breathing(el)))}>{p.verb}</span>
      <Show when={p.target}><span class="target cut" data-tip={p.target} data-cut>{p.target}</span></Show>
      <span class="note cut">{p.note}</span>
      <Show when={p.body}><Icon name="chevron-right" small class="chev" /></Show>
    </>
  );
  return (
    <div class={`act ${p.state}`} classList={{ open: open() && !!p.body }}>
      <Show when={p.body} fallback={<div class="head">{head()}</div>}>
        <button class="head" aria-expanded={open()} onClick={() => { touched = true; setOpen(!open()); }}>{head()}</button>
      </Show>
      <Show when={open() && p.body}><div class="body">{untrack(() => p.body!())}</div></Show>
    </div>
  );
}

function Terminal(p: { command: string; output: string; live: boolean }) {
  let el!: HTMLDivElement;
  createEffect(on(() => p.output, () => p.live && (el.scrollTop = el.scrollHeight)));
  return (
    <div class="term selectable" ref={el}>
      <div class="cmd">{p.command}</div>
      <Growing text={p.output.replace(/\x1b\[[0-?]*[ -/]*[@-~]/g, "").trimEnd()} />
    </div>
  );
}

function ChangeDiff(p: { ids: number[] }) {
  const [diff] = createResource(() => p.ids.join(), () => call("diff", { id: app.open!.meta.id, ids: p.ids }).catch(() => null));
  return <Show when={diff()} fallback={<div class="bone" style="height: 90px" />}>{(d) => <DiffView diff={d()} />}</Show>;
}

function ToolLine(p: { t: Tool }) {
  const live = () => p.t.state === "running" || p.t.state === "waiting";
  const v = () => verbOf(p.t.name);
  const verb = () => (live() ? v()[2] : p.t.state === "blocked" ? `Did not ${v()[3].toLowerCase()}` : p.t.state === "failed" && p.t.name !== "run_command" ? `Could not ${v()[3].toLowerCase()}` : p.t.name === "write_file" && p.t.state === "done" && p.t.note === "" && p.t.removed > 0 ? "Rewrote" : v()[1]);
  const lines = () => p.t.added + p.t.removed > 0 && (
    <span class="num"><span class="plus">+{p.t.added}</span> <span class="minus">−{p.t.removed}</span> </span>
  );
  const note = () => (
    <>
      {lines()}
      {p.t.state === "waiting" ? "waits for your answer" : p.t.note}
      <Show when={p.t.name === "run_command" && p.t.ms > 900}> {secs(p.t.ms)}</Show>
    </>
  );
  const firstLine = () => p.t.target.split("\n")[0];
  return (
    <Switch fallback={<Act icon={v()[0]} verb={verb()} target={p.t.target} note={note()} state={p.t.state} body={p.t.output ? () => <div class="term selectable">{p.t.output}</div> : undefined} />}>
      <Match when={p.t.name === "run_command"}>
        <Act icon="terminal" verb={verb()} target={firstLine()} note={note()} state={p.t.state} start={live()} body={() => <Terminal command={p.t.target} output={p.t.output} live={live()} />} />
      </Match>
      <Match when={p.t.changes.length > 0}>
        <Act icon={v()[0]} verb={verb()} target={p.t.target} note={note()} state={p.t.state} body={() => <ChangeDiff ids={p.t.changes} />} />
      </Match>
    </Switch>
  );
}

function CheckLine(p: { c: Check }) {
  const words: Record<string, string> = { running: "Checking the result", waiting: "Checking the result", done: "Checked", failed: "Check failed", stopped: "Check was inconclusive", blocked: "Check was not allowed" };
  return (
    <Act icon={p.c.state === "done" ? "check" : p.c.state === "failed" ? "x" : "list-checks"} verb={words[p.c.state]} target={p.c.command} state={p.c.state === "done" ? "passed" : p.c.state}
      note={p.c.state === "done" ? `passes, ${secs(p.c.ms)}` : ""} start={p.c.state === "running"} body={() => <Terminal command={p.c.command} output={p.c.output} live={p.c.state === "running"} />} />
  );
}

function Thought(p: { text: string; ms: number; live: boolean }) {
  const [open, setOpen] = createSignal(false);
  return (
    <div class="thought" classList={{ open: open() }}>
      <button onClick={() => setOpen(!open())} aria-expanded={open()}>
        <Show when={p.live} fallback={<Icon name="chevron-right" small class="chev" />}><Pulse /></Show>
        {p.live ? "Thinking" : `Thought for ${secs(p.ms)}`}
      </button>
      <Show when={open()}><div class="selectable">{p.text}</div></Show>
    </div>
  );
}

const offers: Record<C.Offer, string> = { retry_unrestricted: "Ask again with refusals off", retry_stronger: "Ask again, stronger", allow_local: "Allow for this project", continue: "Continue" };

async function take(offer: C.Offer, turn: number) {
  const s = app.open!;
  const id = s.meta.id;
  if (offer === "continue") return act("send", { id, text: "Continue.", files: [] });
  if (offer === "allow_local") {
    await act("update_project", { project: { ...s.project, settings: { ...s.project.settings, allow_local: true } } });
    toast("This project's commands may now reach programs on this computer.");
    return;
  }
  const strong = offer === "retry_stronger" ? (app.status?.profile?.strong ?? null) : null;
  if (!(await act("set_mode", { id, off: true, strength: strong }))) return;
  const back = await act("rewind", { id, turn, files: true, force: false });
  if (back?.[0]) await act("send", { id, text: back[0], files: [] });
}

function Notice(p: { n: Extract<C.ItemBody, { kind: "notice" }>; turn: number; last: boolean }) {
  return (
    <div class={`notice ${p.n.level}`}>
      <Icon name={p.n.level === "info" ? "info" : "circle-alert"} small />
      <span class="selectable">{p.n.text}</span>
      <Show when={p.n.offer && (p.last || p.n.offer === "allow_local") && !busy()}>
        <button class="btn small" onClick={() => take(p.n.offer!, p.turn)}>{offers[p.n.offer!]}</button>
      </Show>
    </div>
  );
}

/** Goes back to before a message, with or without the files. */
async function back(turn: number, edit: boolean) {
  const id = app.open!.meta.id;
  const touched = app.open!.changes.some((c) => !c.undone && c.turn >= turn);
  const a = await ask({
    title: edit ? "Edit this message and start again from here?" : "Go back to before this message?",
    text: touched ? "Everything after it is removed from the conversation. The files can go back too, or stay as they are." : "Everything after it is removed from the conversation.",
    yes: touched ? "Also undo the files" : "Go back",
    other: touched ? "Keep the files" : undefined,
  });
  if (a === "no") return;
  let r = await act("rewind", { id, turn, files: touched && a === "yes", force: false });
  if (r?.[1].conflicts.length) {
    const b = await ask({ title: "Some files were changed since", text: `${r[1].conflicts.join(", ")}\n\nGoing back would overwrite those changes.`, yes: "Overwrite", bad: true });
    if (b !== "yes") return;
    r = await act("rewind", { id, turn, files: true, force: true });
  }
  if (r) fill(r[0]);
}

async function undoTurn(turn: number) {
  const s = app.open!;
  const paths = s.changes.filter((c) => !c.undone && c.turn === turn).map((c) => c.path);
  const r = await act("undo", { id: s.meta.id, paths, undo: true, force: false });
  if (!r) return;
  if (r.files.length) toast(`Undone: ${many(r.files.length, "file")}.`, { action: { label: "Restore", run: () => void act("undo", { id: s.meta.id, paths: r.files, undo: false, force: false }) } });
  if (r.conflicts.length) toast(`Left alone, because they were changed since: ${r.conflicts.join(", ")}`, { bad: true });
}

/** From "plan only" to work, with what you chose for new sessions. */
async function carryOut() {
  const id = app.open!.meta.id;
  const permission = app.settings.permission === "plan" ? "auto" : app.settings.permission;
  if ((await act("set_permission", { id, permission })) !== undefined) await act("send", { id, text: "Carry out the plan.", files: [] });
}

type Part = { kind: "acts"; items: C.Item[] } | { kind: "one"; item: C.Item };
type Turn = { n: number; parts: Part[] };

function group(items: C.Item[]): Turn[] {
  const turns: Turn[] = [];
  for (const item of items) {
    let t = turns[turns.length - 1];
    if (!t || t.n !== item.turn) turns.push((t = { n: item.turn, parts: [] }));
    const last = t.parts[t.parts.length - 1];
    if (item.body.kind === "tool" || item.body.kind === "check") {
      if (last?.kind === "acts") last.items.push(item);
      else t.parts.push({ kind: "acts", items: [item] });
    } else t.parts.push({ kind: "one", item });
  }
  return turns;
}

function One(p: { item: C.Item; last: boolean }) {
  const b = () => p.item.body;
  const live = () => p.last && app.open?.state === "working";
  return (
    <Switch>
      <Match when={b().kind === "user" && (b() as Extract<C.ItemBody, { kind: "user" }>)}>
        {(u) => (
          <div class="you" data-item={p.item.id}>
            <div class="words selectable">
              {u().text}
              <Show when={u().files.length}>
                <div class="files"><For each={u().files}>{(f) => <span class="file"><Icon name="file-text" small />{f}</span>}</For></div>
              </Show>
            </div>
            <div class="tools">
              <CopyButton text={() => u().text} />
              <Show when={!busy()}>
                <IconButton small icon="pencil" label="Edit and start again from here" onClick={() => back(p.item.turn, true)} />
                <IconButton small icon="rotate-ccw" label="Go back to before this message" onClick={() => back(p.item.turn, false)} />
              </Show>
            </div>
          </div>
        )}
      </Match>
      <Match when={b().kind === "assistant" && (b() as Extract<C.ItemBody, { kind: "assistant" }>)}>
        {(a) => <div data-item={p.item.id}><Markdown text={a().text} live={live()} /></div>}
      </Match>
      <Match when={b().kind === "thinking" && (b() as Extract<C.ItemBody, { kind: "thinking" }>)}>{(t) => <Thought text={t().text} ms={t().ms} live={live()} />}</Match>
      <Match when={b().kind === "notice" && (b() as Extract<C.ItemBody, { kind: "notice" }>)}>{(n) => <Notice n={n()} turn={p.item.turn} last={p.last || p.item.turn === app.open?.meta.turns} />}</Match>
      <Match when={b().kind === "end" && (b() as Extract<C.ItemBody, { kind: "end" }>)}>
        {(e) => {
          const files = () => app.open?.changes.filter((c) => !c.undone && c.turn === p.item.turn) ?? [];
          const speed = () => `${e().steps} steps, ${e().tokens_read} tokens read, ${e().tokens_written} written${e().tokens_per_s ? ` at ${Math.round(e().tokens_per_s)} per second` : ""}`;
          return (
            <div class="ending">
              <span class="sum num" data-tip={speed()}>{e().stopped ? "Stopped after " : ""}{secs(e().ms)}</span>
              <Show when={files().length}>
                <button class="chip" onClick={() => set("panel", "changes")}><Icon name="file-pen" small />{many(files().length, "file")} changed</button>
                <Show when={!busy()}><button class="chip" onClick={() => undoTurn(p.item.turn)}><Icon name="undo-2" small />Undo</button></Show>
              </Show>
              <Show when={app.open?.meta.permission === "plan" && p.item.turn === app.open.meta.turns && !e().stopped && !busy()}>
                <button class="btn small" onClick={carryOut}><Icon name="play" small />Carry out the plan</button>
              </Show>
              <Show when={extra() && app.settings.effects.eye && !busy()}><IconButton small class="again" icon="eye" label="Read it again with the eye" onClick={(ev) => extra()!.replay((ev.currentTarget as HTMLElement).closest(".turn"))} /></Show>
            </div>
          );
        }}
      </Match>
    </Switch>
  );
}

/** What is happening right now, when the transcript itself doesn't show it. */
function Busy() {
  const s = () => app.open!;
  const text = () => {
    const d = app.draft;
    if (s().state === "queued") return "Waiting for another session to finish";
    if (s().state === "loading") return app.engine.state === "loading" ? `Loading ${app.engine.model}` : "Loading the model";
    if (d) return `${verbOf(d.name)[2]} ${d.target || "…"}${d.lines > 3 ? `, ${d.lines} lines so far` : ""}`;
    return "Thinking";
  };
  const shown = () => {
    if (s().state === "queued" || s().state === "loading") return true;
    if (s().state !== "working") return false;
    const last = s().items[s().items.length - 1]?.body;
    return !!app.draft || last?.kind === "user" || (last?.kind === "tool" && last.state !== "running") || (last?.kind === "check" && last.state !== "running") || last?.kind === "notice";
  };
  return <Show when={shown()}><div class="busy" role="status"><Pulse /><span class="verb" ref={breathing}>{text()}</span></div></Show>;
}

export function Transcript(p: { scroller: (el: HTMLDivElement) => void; onAway: (away: boolean) => void }) {
  let el!: HTMLDivElement, inner!: HTMLDivElement;
  let follow = true;
  const turns = createMemo(() => group(app.open?.items ?? []));
  const stick = () => follow && (el.scrollTop = el.scrollHeight);

  onMount(() => {
    p.scroller(el);
    const grow = new ResizeObserver(stick);
    grow.observe(inner);
    grow.observe(el); // the window, or the room the message box needs
    onCleanup(() => grow.disconnect());
  });
  // a session opens at its end, or at the entry a search found
  createEffect(on(() => app.open?.meta.id, () => {
    follow = true;
    requestAnimationFrame(() => {
      const item = goto();
      const hit = item && el.querySelector<HTMLElement>(`[data-item="${item}"]`);
      if (hit) {
        follow = false;
        hit.scrollIntoView({ block: "center" });
        hit.animate([{ background: "var(--need-tint)" }, { background: "transparent" }], { duration: 1800, easing: "ease-out" });
        setGoto(null);
      } else stick();
    });
  }));
  // Only going up stops the following. Text that grows or is laid out anew also moves the end away for a moment, which
  // must not: then the height is another one, and you didn't touch anything.
  let top = 0, high = 0, touched = -Infinity;
  const touch = () => (touched = performance.now());
  const scrolled = () => {
    const rest = el.scrollHeight - el.scrollTop - el.clientHeight, anew = high !== el.scrollHeight && performance.now() - touched > 600;
    if (rest < 60) follow = true;
    else if (follow && anew) stick();
    else if (el.scrollTop < top - 2) follow = false;
    [top, high] = [el.scrollTop, el.scrollHeight];
    p.onAway(!follow);
  };
  return (
    <div class="scroll" ref={el} onScroll={scrolled} onWheel={touch} onTouchMove={touch} onKeyDown={touch} onPointerDown={touch} onPointerMove={(e) => e.buttons && touch()}>
      <div class="column" ref={inner}>
        <Index each={turns()}>
          {(t, ti) => (
            <div class="turn">
              <Index each={t().parts}>
                {(part, i) => {
                  const last = () => ti === turns().length - 1 && i === t().parts.length - 1;
                  return (
                    <Switch>
                      <Match when={part().kind === "acts" && (part() as Extract<Part, { kind: "acts" }>)}>
                        {(a) => (
                          <div class="acts">
                            <Index each={a().items}>
                              {(x) => (
                                <div data-item={x().id} style="display: contents">
                                  <Switch>
                                    <Match when={x().body.kind === "tool" && (x().body as Tool)}>{(b) => <ToolLine t={b()} />}</Match>
                                    <Match when={x().body.kind === "check" && (x().body as Check)}>{(b) => <CheckLine c={b()} />}</Match>
                                  </Switch>
                                </div>
                              )}
                            </Index>
                          </div>
                        )}
                      </Match>
                      <Match when={part().kind === "one" && (part() as Extract<Part, { kind: "one" }>)}>{(o) => <One item={o().item} last={last()} />}</Match>
                    </Switch>
                  );
                }}
              </Index>
            </div>
          )}
        </Index>
        <Busy />
      </div>
    </div>
  );
}
