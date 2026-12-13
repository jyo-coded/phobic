import type * as C from "@core";
import { createResource, createSignal, For, Match, Show, Switch } from "solid-js";
import { call } from "../api";
import { extra, place, setShelf, shelf } from "../extra";
import { permissions } from "../parts/Composer";
import { Choice, Part, Pick, Pulse, Setting, Toggle } from "../parts/controls";
import { act, app, applyTheme, part, refresh, saveSettings, setPart, toast } from "../state";

const parts = [["general", "General"], ["look", "Look and motion"], ["engine", "Engine and data"]] as const;

export function Settings() {
  return (
    <div class="page">
      <div class="in">
        <h1>Settings</h1>
        <div class="tabs" role="tablist" aria-label="Parts of the settings">
          <For each={parts}>{([id, name]) => <button class="tab" role="tab" aria-selected={part() === id} classList={{ on: part() === id }} onClick={() => setPart(id)}>{name}</button>}</For>
        </div>
        <Switch>
          <Match when={part() === "general"}><General /></Match>
          <Match when={part() === "look"}><Look /></Match>
          <Match when={part() === "engine"}><Engine /></Match>
        </Switch>
      </div>
    </div>
  );
}

function General() {
  const s = () => app.settings;
  return (
    <>
      <Part name="Working">
        <Setting name="New sessions" about="How much the agent may do without asking. You can change it in every session.">
          <Choice label="New sessions" value={s().permission} onChange={(v) => void saveSettings({ permission: v })} options={permissions.map(([v, name]) => [v, name])} />
        </Setting>
        <Setting name="Check before finishing" about="After changes the app runs the project's own tests. If something fails, the agent gets the result back and fixes it before it says it is done.">
          <Toggle on={s().verify} label="Check before finishing" onChange={(v) => void saveSettings({ verify: v })} />
        </Setting>
      </Part>
      <Part name="Computer">
        <Setting name="Unload the model when unused" about="Frees the GPU for other programs. It loads again while you type your next message.">
          <Pick label="Unload the model" value={s().sleep_minutes} onChange={(v) => void saveSettings({ sleep_minutes: v })} options={[[3, "After 3 minutes"], [10, "After 10 minutes"], [30, "After 30 minutes"], [120, "After 2 hours"], [0, "Never"]]} />
        </Setting>
        <Setting name="Context size" about="How much the model can keep in mind. Automatic picks the most that runs well on your GPU; more than that makes it slower.">
          <Pick label="Context size" value={s().context} onChange={async (v) => { await saveSettings({ context: v }); await act("unload"); }} options={[[0, "Automatic"], [8192, "8,192 tokens"], [12288, "12,288 tokens"], [16384, "16,384 tokens"], [32768, "32,768 tokens"], [65536, "65,536 tokens"]]} />
        </Setting>
      </Part>
    </>
  );
}

function Engine() {
  const s = () => app.settings;
  const [url, setUrl] = createSignal(s().engine_url);
  const [model, setModel] = createSignal(s().engine_model);
  const changed = () => url().trim() !== s().engine_url || model().trim() !== s().engine_model;
  const connect = async () => {
    const before = { engine_url: s().engine_url, engine_model: s().engine_model };
    await act("unload");
    await saveSettings({ engine_url: url().trim(), engine_model: model().trim() });
    if (!url().trim()) { toast("The built-in engine is used again."); return refresh(); }
    if ((await act("wake")) === undefined) { // the message says what went wrong
      await saveSettings(before);
      await act("unload");
    } else toast("Connected.");
    await refresh();
  };
  return (
    <>
      <Part name="Another engine" about="Already running Colibri, LM Studio, Ollama or another server with an OpenAI-compatible address? The agent can use it. Only engines on this computer are accepted, so your code stays here. The refusal switch needs the built-in engine.">
        <form class="set connect" onSubmit={(e) => { e.preventDefault(); if (changed()) void connect(); }}>
          <label>Address<input class="field mono" placeholder="http://127.0.0.1:1234" value={url()} onInput={(e) => setUrl(e.currentTarget.value)} /></label>
          <label>Model<input class="field mono" placeholder="The first it offers" value={model()} onInput={(e) => setModel(e.currentTarget.value)} /></label>
          <button class="btn" disabled={!changed()}>{url().trim() || !s().engine_url ? "Connect" : "Use the built-in engine"}</button>
        </form>
      </Part>
      <Part name="Your data">
        <Setting name="Everything is in one folder" about={<>Sessions, file versions, models and logs are in <span class="mono selectable">{app.status?.home}</span>. Nothing is sent anywhere, and there is no account.</>} />
      </Part>
      <Show when={import.meta.env.DEV}><p class="dim" style="margin-top: 18px">Development build</p></Show>
    </>
  );
}

// -------------------------------------------------------------------- look and motion

type Switch1 = Exclude<{ [K in keyof C.Effects]: C.Effects[K] extends boolean ? K : never }[keyof C.Effects], "on" | "eye">;
const eyeSwitches: [Switch1, string, string][] = [
  ["pointer", "Line to your pointer", "A dashed line runs from the pupil to a small frame around the pointer, wherever you move it."],
  ["rise", "Rising characters", "The characters it is made of move from bottom to top, faster while the model writes."],
  ["gauge", "Readout", "Figures on a line above the eye: where it looks, and what the model really sends. Nothing in it is made up."],
  ["scan", "Reads your request", "It goes through your words when they arrive."],
  ["track", "Follows the work", "It follows the answer, the output of commands and the files it changes."],
  ["idle", "A life of its own", "It blinks, glances around, watches your pointer and dozes off."],
];
const textSwitches: [Switch1, string, string][] = [
  ["theme", "Terminal look", "The colours above, one typeface for the whole window, and the prompt of a terminal."],
  ["line", "Status line", "What the agent is doing right now, and its last step as a command."],
  ["field", "Characters in the message box", "They lie faintly behind your text and light up around the pointer or your finger."],
  ["reveal", "Words settle in", "New words appear out of loose characters. The text is there from the start."],
  ["replay", "Words vanish when read again", "With “Read it again” the words go as the eye passes, and come back a few seconds later."],
  ["zap", "Passing band", "Loose characters sweep from left to right when you open another page or session."],
];

/** The optional package with the eye. Without it nothing of it is in the app but this part of the settings. */
function Look() {
  const [list] = createResource(shelf, () => call("packages"));
  const [busy, setBusy] = createSignal(false);
  const pack = () => list()?.find((p) => p.id === "eye");
  const fx = () => app.settings.effects;
  const change = (c: Partial<C.Effects>) => saveSettings({ effects: { ...fx(), ...c } });
  const install = async () => {
    setBusy(true);
    const ok = (await act("install_package", { id: "eye" })) !== undefined;
    setBusy(false);
    if (!ok) return;
    await change({ on: true });
    setShelf((n) => n + 1);
  };
  const remove = async () => {
    await change({ on: false });
    await act("remove_package", { id: "eye" });
    setShelf((n) => n + 1);
  };
  const Rows = (p: { of: [Switch1, string, string][]; off?: boolean }) => (
    <For each={p.of}>{([key, name, about]) => <Setting name={name} about={about} off={p.off}><Toggle on={fx()[key]} label={name} disabled={p.off} onChange={(on) => void change({ [key]: on })} /></Setting>}</For>
  );
  return (
    <>
      <Part name="Window">
        <Setting name="Appearance" about={fx()?.on && fx().theme && pack()?.installed ? "The theme below decides while the terminal look is on." : undefined} off={fx()?.on && fx().theme && pack()?.installed}>
          <Choice label="Appearance" value={(app.settings.theme || "system") as "system" | "light" | "dark"} onChange={(v) => { void saveSettings({ theme: v }); applyTheme(); }} options={[["system", "As Windows", "monitor"], ["light", "Light", "sun"], ["dark", "Dark", "moon"]]} />
        </Setting>
      </Part>
      <Show when={pack()}>
        {(p) => (
          <>
            <Part name="Eye and terminal look" about="An optional package: a companion drawn from the characters it reads, 28 themes, and a terminal look. It shows what the agent is really doing, and it protects nothing: that is the guard's work, with or without it.">
              <Show when={p().installed} fallback={
                <Setting name="Not installed" about={`${Math.round(p().size / 1024)} KB, comes with the app. You can remove it at any time.`}>
                  <button class="btn main" disabled={busy()} onClick={install}><Show when={busy()}><Pulse /></Show>Install</button>
                </Setting>
              }>
                <Setting name="Everything in this package" about="Off: the app looks and works as if it were not installed.">
                  <button class="btn quiet" onClick={remove}>Remove the package</button>
                  <Toggle on={fx().on} label="Eye and terminal look" onChange={(on) => void change({ on })} />
                </Setting>
                <Show when={fx().on}>
                  <Setting name="Low motion" about="Poses instead of movements, no line, nothing that rises or sweeps. Always so when Windows is set to show no animations.">
                    <Toggle on={fx().calm} label="Low motion" onChange={(on) => void change({ calm: on })} />
                  </Setting>
                </Show>
              </Show>
            </Part>
            <Show when={p().installed && fx().on && extra()}>
              <Part name="Theme" about="By HANCORE, under the MIT licence. The button in the message box changes it too." bare><div ref={place("themes")} /></Part>
              <Part name="The eye">
                <Setting name="Show the eye" about="Drag it anywhere, pull its corner to resize it, double-click to send it back. It stays behind the text.">
                  <Toggle on={fx().eye} label="Show the eye" onChange={(on) => void change({ eye: on })} />
                </Setting>
                <Setting name="Size" about={`${fx().width} pixels wide`} off={!fx().eye}>
                  <input class="slide" type="range" min="140" max="440" step="10" aria-label="Size of the eye" disabled={!fx().eye} value={fx().width} style={{ "--part": (fx().width - 140) / 300 }} onInput={(e) => void change({ width: Number(e.currentTarget.value) })} />
                </Setting>
                <Setting name="Place" about={fx().place ? "Where you put it. Drag the mark, or use the arrow keys." : "Finds free room by itself. Drag the mark, or use the arrow keys."} off={!fx().eye}>
                  <Show when={fx().place}><button class="btn quiet" onClick={() => void change({ place: null })}>Automatic</button></Show>
                  <Pad value={fx().place} disabled={!fx().eye} onChange={(place) => void change({ place })} />
                </Setting>
                <Rows of={eyeSwitches} off={!fx().eye} />
              </Part>
              <Part name="Text and window"><Rows of={textSwitches} /></Part>
            </Show>
          </>
        )}
      </Show>
    </>
  );
}

/** A small picture of the window with a mark in it: where the eye is. */
function Pad(p: { value: [number, number] | null; disabled?: boolean; onChange: (v: [number, number]) => void }) {
  const at = () => p.value ?? [1, 0.62];
  const keep = (v: number) => Math.round(Math.max(0, Math.min(1, v)) * 1000) / 1000;
  const to = (x: number, y: number) => !p.disabled && p.onChange([keep(x), keep(y)]);
  const point = (e: PointerEvent & { currentTarget: HTMLElement }) => { const r = e.currentTarget.getBoundingClientRect(); to((e.clientX - r.x - 11) / (r.width - 22), (e.clientY - r.y - 7) / (r.height - 14)); };
  const keys = (e: KeyboardEvent) => {
    const [x, y] = at(), d = e.shiftKey ? 0.1 : 0.02, next = { ArrowLeft: [x - d, y], ArrowRight: [x + d, y], ArrowUp: [x, y - d], ArrowDown: [x, y + d] }[e.key];
    if (next) { e.preventDefault(); to(next[0], next[1]); }
  };
  return (
    <div class="pad" classList={{ auto: !p.value }} role="slider" tabindex={p.disabled ? -1 : 0} aria-label="Place of the eye" aria-disabled={p.disabled} aria-valuenow={Math.round(at()[0] * 100)} aria-valuemin="0" aria-valuemax="100"
      aria-valuetext={p.value ? `${Math.round(at()[0] * 100)} percent from the left, ${Math.round(at()[1] * 100)} percent from the top` : "automatic"} onKeyDown={keys}
      onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); point(e); }} onPointerMove={(e) => e.currentTarget.hasPointerCapture(e.pointerId) && point(e)}>
      <i style={{ left: `${at()[0] * 100}%`, top: `${at()[1] * 100}%` }} />
    </div>
  );
}
