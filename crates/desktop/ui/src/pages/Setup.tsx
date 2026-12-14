// First start: what you'll use it for, a look at the computer (if you agree), a model that fits, the sandbox, a project.
import type * as C from "@core";
import { createResource, createSignal, For, Match, onMount, Show, Switch } from "solid-js";
import { call } from "../api";
import { gb, Pulse } from "../parts/controls";
import { Icon } from "../parts/Icon";
import { act, app, pickProject, refresh, saveSettings, set, toast } from "../state";
import { Download } from "./Models";

type Step = "purpose" | "look" | "model" | "sandbox" | "project";
const order: Step[] = ["purpose", "look", "model", "sandbox", "project"];

const places: Record<C.Placement, string> = { gpu: "runs fully on your GPU", experts: "uses GPU and RAM together", split: "runs partly from RAM, slower", cpu: "runs on the CPU, slow" };

export function Setup() {
  const first = (): Step => {
    const s = app.status;
    if (!s?.purpose) return "purpose";
    if (!s.ready) return s.engine_installed && s.hardware_consent ? "model" : "look";
    return app.sandbox?.supported && !app.sandbox.enforced ? "sandbox" : "project";
  };
  const [step, setStep] = createSignal<Step>(first());
  const next = () => setStep(order[order.indexOf(step()) + 1] ?? "project");
  const done = () => { set("page", "session"); void refresh(); };

  return (
    <div class="setup">
      <Switch>
        <Match when={step() === "purpose"}><Purpose next={next} /></Match>
        <Match when={step() === "look"}><Look next={next} /></Match>
        <Match when={step() === "model"}><Choose next={next} /></Match>
        <Match when={step() === "sandbox"}><Sandbox next={next} /></Match>
        <Match when={step() === "project"}><Project done={done} /></Match>
      </Switch>
      <div class="trail" aria-hidden="true"><For each={order}>{(s) => <i classList={{ on: order.indexOf(s) <= order.indexOf(step()) }} />}</For></div>
    </div>
  );
}

function Purpose(p: { next: () => void }) {
  const [list] = createResource(() => call("purposes", {}));
  const [pick, setPick] = createSignal(app.status?.purpose ?? "coding");
  return (
    <div class="step">
      <h1>PHOBIC, a coding agent that runs entirely on your computer</h1>
      <p class="lead">No account, no subscription, and your code never leaves this machine. What will you mostly use it for?</p>
      <div class="options" role="radiogroup">
        <For each={list()}>{([id, text]) => <button role="radio" aria-checked={pick() === id} classList={{ on: pick() === id }} onClick={() => setPick(id)}><span class="ring" />{text}</button>}</For>
      </div>
      <div class="next"><button class="btn main" onClick={async () => { await saveSettings({ purpose: pick() }); p.next(); }}>Continue</button></div>
    </div>
  );
}

function Look(p: { next: () => void }) {
  const [busy, setBusy] = createSignal(false);
  const [hw, setHw] = createSignal<C.Hardware | null>(null);
  const go = async () => {
    setBusy(true);
    await saveSettings({ hardware_consent: true });
    if (!app.status?.engine_installed) await act("install_engine");
    setHw((await act("hardware", { fresh: true })) ?? null);
    await refresh();
    setBusy(false);
  };
  const gpu = () => hw()?.gpus.find((g) => !g.integrated) ?? hw()?.gpus[0];
  return (
    <div class="step">
      <Show when={hw()} fallback={
        <>
          <h1>May the app look at your hardware?</h1>
          <p class="lead">It reads the graphics card, memory and free disk space to pick a model that runs well here. The answer stays on this computer. It also downloads the engine that runs models: llama.cpp, 37 MB, checked against its published fingerprint.</p>
          <Show when={busy()} fallback={<div class="next"><button class="btn main" onClick={go}>Look at my hardware</button></div>}>
            <div style="margin-top: 26px"><Show when={app.downloads.engine} fallback={<Pulse />}><Download what="engine" /></Show></div>
          </Show>
        </>
      }>
        {(h) => (
          <>
            <h1>{gpu() ? (gpu()!.integrated ? "This computer can run smaller models" : `Your ${gpu()!.name.replace(/NVIDIA |GeForce |AMD /g, "")} will do the work`) : "Models will run on your processor"}</h1>
            <p class="lead">{gpu() ? `${gb(gpu()!.vram_mb)} of graphics memory, ${gb(gpu()!.free_mb)} of it free. ` : ""}{gb(h().ram_mb)} of RAM and {gb(h().disk_free_mb)} of free disk space.</p>
            <div class="next"><button class="btn main" onClick={p.next}>See which models fit</button></div>
          </>
        )}
      </Show>
    </div>
  );
}

function Choose(p: { next: () => void }) {
  const [models] = createResource(() => call("models", {}).then((l) => l.filter((m) => m.placement && (m.fits_disk || m.installed)).slice(0, 4)));
  const [pick, setPick] = createSignal("");
  const [getting, setGetting] = createSignal(false);
  const chosen = () => models()?.find((m) => m.id === pick()) ?? models()?.[0];
  const go = async () => {
    const m = chosen()!;
    setGetting(true);
    const ok = await (m.installed ? call("choose_model", { id: m.id }) : call("install_model", { id: m.id })).then(() => true, (e) => { toast(String(e), { bad: String(e) !== "Cancelled." }); return false; });
    setGetting(false);
    await refresh();
    if (ok) p.next();
  };
  return (
    <div class="step">
      <h1>These models fit</h1>
      <p class="lead">The first one is the best match for this computer. You can add others later.</p>
      <div class="options" role="radiogroup">
        <For each={models()} fallback={<div class="bone" style="height: 160px" />}>
          {(m) => (
            <button role="radio" aria-checked={chosen()?.id === m.id} classList={{ on: chosen()?.id === m.id }} disabled={getting()} onClick={() => setPick(m.id)}>
              <span class="ring" />
              <span style="flex: 1"><span style="font-weight: 500">{m.name}</span><span class="more">{m.installed ? "Already here" : `${gb(m.size_mb)} download`}, {places[m.placement!]}{m.speed >= 1 ? `, about ${Math.round(m.speed)} tokens per second` : ""}</span></span>
              <Show when={m.has_profile || m.tested}><span class="dim">Tested</span></Show>
            </button>
          )}
        </For>
      </div>
      <div class="next">
        <Show when={getting()} fallback={<button class="btn main" disabled={!chosen()} onClick={go}>{chosen()?.installed ? "Use this model" : "Download"}</button>}>
          <div style="flex: 1"><Show when={chosen() && !chosen()!.installed} fallback={<Pulse />}><Download what={chosen()!.id} /></Show></div>
          <button class="btn quiet" onClick={() => act("cancel")}>Cancel</button>
        </Show>
      </div>
    </div>
  );
}

function Sandbox(p: { next: () => void }) {
  const [busy, setBusy] = createSignal(false);
  onMount(() => { if (!app.sandbox?.supported || app.sandbox.enforced) p.next(); });
  const go = async () => {
    setBusy(true);
    const ok = (await act("sandbox_setup")) !== undefined;
    await refresh();
    setBusy(false);
    if (ok) p.next();
  };
  return (
    <div class="step">
      <h1>Let Windows hold the agent's commands</h1>
      <p class="lead">Agents run programs. With this, those programs run as a separate Windows account that can't open your personal files, can only change the project you are working on, and can't reach the internet behind your back. It also means far fewer questions while you work.</p>
      <p class="lead">Windows asks for admin rights once, to create the account and its network rules. You can remove everything again under Protection.</p>
      <div class="next">
        <Show when={!busy()} fallback={<><Pulse /><span class="dim">Answer Windows' question, then this takes about a minute.</span></>}>
          <button class="btn main" onClick={go}>Set it up</button><button class="btn quiet" onClick={p.next}>Not now</button>
        </Show>
      </div>
    </div>
  );
}

function Project(p: { done: () => void }) {
  return (
    <div class="step">
      <h1>Ready. Open a project</h1>
      <p class="lead">Choose a folder with code in it, or an empty one to start something new. The agent only works inside that folder.</p>
      <div class="next"><button class="btn main" onClick={async () => { await pickProject(); if (app.open) p.done(); }}><Icon name="folder-open" small />Choose a folder</button><button class="btn quiet" onClick={p.done}>Later</button></div>
    </div>
  );
}
