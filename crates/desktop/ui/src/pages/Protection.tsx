// What protects you, how well it holds, and what it decided.
import type * as C from "@core";
import { createMemo, createResource, createSignal, For, Show } from "solid-js";
import { call, type Probe } from "../api";
import { EventLine } from "../parts/Panel";
import { ask, Choice, Pulse, Toggle } from "../parts/controls";
import { Icon } from "../parts/Icon";
import { act, app, refresh, saveSettings, set, toast } from "../state";

async function status() {
  const s = await act("sandbox_status");
  if (s) set("sandbox", s);
}

export function Protection() {
  const [work, setWork] = createSignal("");
  const [probes, setProbes] = createSignal<Probe[] | null>(null);
  const on = () => !!app.sandbox?.enforced && !app.settings.sandbox_off;

  const setup = async () => {
    setWork("setup");
    const steps = await act("sandbox_setup");
    await status();
    setWork("");
    if (steps) { toast("Done. Windows now holds the agent's commands."); void test(); }
  };
  const test = async () => {
    setWork("test");
    setProbes((await act("sandbox_test")) ?? null);
    setWork("");
  };
  const remove = async () => {
    const a = await ask({ title: "Remove the sandbox?", text: "Its two accounts, the network filters and every permission it was given are deleted. The agent asks more often afterwards, and commands could ignore the guard's network checks. Windows asks for admin rights.", yes: "Remove", bad: true });
    if (a !== "yes") return;
    setWork("remove");
    if (await act("sandbox_remove")) toast("The sandbox is removed completely.");
    setProbes(null);
    await status();
    setWork("");
  };
  const failed = () => probes()?.filter((p) => !p.pass && !p.known_limit).length ?? 0;

  return (
    <div class="page">
      <div class="in">
        <h1>Protection</h1>
        <p class="lead">Everything the agent does passes these layers, whatever the model says and whether refusals are on or off.</p>

        <div class="layers">
          <div class="layer held">
            <Icon name="shield-check" /><h3>The guard checks every step</h3>
            <p>Reading, writing, commands and web pages are judged before they happen. Keys, passwords, browser data and system folders are off limits. Nothing the model says can change these rules.</p>
          </div>
          <div class="layer" classList={{ held: on(), loose: !on() }}>
            <Icon name={on() ? "shield-check" : "shield-alert"} />
            <h3>{on() ? "Windows holds the commands" : "Commands are checked, but not held"}</h3>
            <p>
              <Show when={on()} fallback={app.settings.sandbox_off && app.sandbox?.enforced ? "The sandbox is set up but switched off. A program could ignore the guard's network checks or change files outside your project." : "Until this is set up, a program the agent starts could ignore the guard's network checks or change files outside your project. Setting it up takes a minute and asks for admin rights once."}>
                Commands run as a separate Windows account that can't open your personal folder, can only change the project, and has no network except through the guard.
              </Show>
            </p>
            <div class="side-act">
              <Show when={!work()} fallback={<Pulse />}>
                <Show when={app.sandbox?.enforced} fallback={<button class="btn main" disabled={app.sandbox?.supported === false} onClick={setup}>Set up</button>}>
                  <Toggle on={!app.settings.sandbox_off} label="Run commands in the sandbox" onChange={(v) => void saveSettings({ sandbox_off: !v })} />
                </Show>
              </Show>
            </div>
          </div>
          <div class="layer held">
            <Icon name="network" /><h3>Connections go through one door</h3>
            <p>Package registries and code hosts are open. Any other site asks the first time. Private addresses and this computer's own services stay closed.</p>
          </div>
          <div class="layer held">
            <Icon name="undo-2" /><h3>Changes can be taken back</h3>
            <p>Both versions of every changed file are kept with the session, also for files a command changed.</p>
          </div>
        </div>

        <Show when={app.sandbox?.enforced}>
          <h2>Does it hold?</h2>
          <p class="sub">The app tries to break out of its own sandbox and shows what happened. It takes a few seconds.</p>
          <Show when={probes()}>
            {(list) => (
              <>
                <p style="margin-bottom: 6px"><Show when={failed()} fallback="Everything that can be enforced held."><span class="minus">{failed()} attempts got through. Run the setup again.</span></Show></p>
                <div class="probes">
                  <For each={list()}>
                    {(p) => (
                      <div class={`probe ${p.pass ? "held" : p.known_limit ? "limit" : "open"}`}>
                        <Icon name={p.pass ? "check" : p.known_limit ? "info" : "x"} small /><span>{p.what}</span><span class="d">{p.detail}</span>
                      </div>
                    )}
                  </For>
                </div>
              </>
            )}
          </Show>
          <div style="display: flex; gap: 8px; margin-top: 12px; align-items: center">
            <button class="btn" disabled={!!work()} onClick={test}><Show when={work() === "test"} fallback={<Icon name="play" small />}><Pulse /></Show>{probes() ? "Try again" : "Try to break out"}</button>
            <button class="btn quiet" disabled={!!work()} onClick={remove}>Remove the sandbox…</button>
          </div>
        </Show>

        <Sites />
        <Log />
      </div>
    </div>
  );
}

function Sites() {
  const [name, setName] = createSignal("");
  const clean = () => name().trim().toLowerCase().replace(/^https?:\/\//, "").replace(/\/.*$/, "");
  const ok = () => /^(\*\.)?([a-z0-9-]+\.)+[a-z0-9-]{2,}$/.test(clean());
  const add = (k: "allowed_hosts" | "blocked_hosts") => {
    const other = k === "allowed_hosts" ? "blocked_hosts" : "allowed_hosts";
    void saveSettings({ [k]: [...app.settings[k].filter((h) => h !== clean()), clean()], [other]: app.settings[other].filter((h) => h !== clean()) } as Partial<C.Settings>);
    setName("");
  };
  const Site = (p: { host: string; k: "allowed_hosts" | "blocked_hosts" }) => (
    <span class="site" classList={{ blocked: p.k === "blocked_hosts" }}>{p.host}
      <button class="icon small" aria-label={`Forget ${p.host}`} title="Forget" onClick={() => saveSettings({ [p.k]: app.settings[p.k].filter((h) => h !== p.host) } as Partial<C.Settings>)}><Icon name="x" small /></button>
    </span>
  );
  return (
    <>
      <h2>Sites</h2>
      <p class="sub">Your own rules, on top of the built-in ones. Subdomains are included.</p>
      <div class="set">
        <div class="about"><div>Hold every connection</div><p>Nothing leaves without your yes, not even to sites that are normally open. Good for looking at what a program does.</p></div>
        <Toggle on={app.settings.hold_connections} label="Hold every connection" onChange={(v) => void saveSettings({ hold_connections: v })} />
      </div>
      <div class="sites">
        <For each={app.settings.allowed_hosts}>{(h) => <Site host={h} k="allowed_hosts" />}</For>
        <For each={app.settings.blocked_hosts}>{(h) => <Site host={h} k="blocked_hosts" />}</For>
      </div>
      <form class="addsite" onSubmit={(e) => { e.preventDefault(); if (ok()) add("allowed_hosts"); }}>
        <input class="field" placeholder="example.com" aria-label="Site" value={name()} onInput={(e) => setName(e.currentTarget.value)} />
        <button class="btn" disabled={!ok()}>Always allow</button>
        <button type="button" class="btn" disabled={!ok()} onClick={() => add("blocked_hosts")}>Block</button>
      </form>
    </>
  );
}

function Log() {
  const [show, setShow] = createSignal<"all" | "deny" | "you" | "network">("all");
  const [words, setWords] = createSignal("");
  const [more, setMore] = createSignal<C.GuardEvent[]>([]);
  const [first] = createResource(() => call("events", { id: null, before: null }).catch(() => []));
  const all = () => [...(first() ?? []), ...more()];
  const list = createMemo(() => all().filter((e) => (show() === "all" || (show() === "deny" && e.verdict === "deny") || (show() === "you" && e.decided_by === "you") || (show() === "network" && e.layer === "network")) && `${e.target} ${e.action}`.toLowerCase().includes(words().toLowerCase())));
  const older = async () => setMore([...more(), ...((await act("events", { id: null, before: all()[all().length - 1].id })) ?? [])]);
  return (
    <>
      <h2>Log</h2>
      <p class="sub">Every decision in all sessions of the last 90 days. It stays on this computer.</p>
      <div class="filters">
        <Choice label="Show" value={show()} onChange={setShow} options={[["all", "All"], ["deny", "Refused"], ["you", "Asked you"], ["network", "Connections"]]} />
        <input class="field" placeholder="Filter" aria-label="Filter" value={words()} onInput={(e) => setWords(e.currentTarget.value)} />
      </div>
      <div class="log">
        <For each={list()} fallback={<div class="empty">{first.loading ? "" : all().length ? "Nothing matches." : "Nothing has been checked yet."}</div>}>{(e) => <EventLine e={e} />}</For>
        <Show when={all().length && all().length % 200 === 0}><button class="btn small" style="margin-top: 10px" onClick={older}>Show older</button></Show>
      </div>
    </>
  );
}

export { refresh };
