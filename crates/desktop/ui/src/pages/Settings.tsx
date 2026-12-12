import type * as C from "@core";
import { createResource, createSignal, For, Show } from "solid-js";
import { call } from "../api";
import { setShelf, shelf } from "../extra";
import { permissions } from "../parts/Composer";
import { Choice, Pulse, Toggle } from "../parts/controls";
import { act, app, applyTheme, refresh, saveSettings, toast } from "../state";

export function Settings() {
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
    <div class="page">
      <div class="in">
        <h1>Settings</h1>

        <h2>Working</h2>
        <div class="set">
          <div class="about"><div>New sessions</div><p>How much the agent may do without asking. You can change it in every session.</p></div>
          <Choice label="New sessions" value={s().permission} onChange={(v) => void saveSettings({ permission: v })} options={permissions.map(([v, name]) => [v, name])} />
        </div>
        <div class="set">
          <div class="about"><div>Check before finishing</div><p>After changes the app runs the project's own tests. If something fails, the agent gets the result back and fixes it before it says it is done.</p></div>
          <Toggle on={s().verify} label="Check before finishing" onChange={(v) => void saveSettings({ verify: v })} />
        </div>

        <h2>Computer</h2>
        <div class="set">
          <div class="about"><div>Unload the model when unused</div><p>Frees the GPU for other programs. It loads again while you type your next message.</p></div>
          <select class="field" aria-label="Unload the model" value={String(s().sleep_minutes)} onChange={(e) => void saveSettings({ sleep_minutes: Number(e.currentTarget.value) })}>
            <option value="3">After 3 minutes</option><option value="10">After 10 minutes</option><option value="30">After 30 minutes</option><option value="120">After 2 hours</option><option value="0">Never</option>
          </select>
        </div>
        <div class="set">
          <div class="about"><div>Context size</div><p>How much the model can keep in mind. Automatic picks the most that runs well on your GPU; more than that makes it slower.</p></div>
          <select class="field" aria-label="Context size" value={String(s().context)} onChange={async (e) => { await saveSettings({ context: Number(e.currentTarget.value) }); await act("unload"); }}>
            <option value="0">Automatic</option><option value="8192">8,192 tokens</option><option value="12288">12,288 tokens</option><option value="16384">16,384 tokens</option><option value="32768">32,768 tokens</option><option value="65536">65,536 tokens</option>
          </select>
        </div>
        <div class="set">
          <div class="about"><div>Appearance</div></div>
          <Choice label="Appearance" value={(s().theme || "system") as "system" | "light" | "dark"} onChange={(v) => { void saveSettings({ theme: v }); applyTheme(); }} options={[["system", "As Windows", "monitor"], ["light", "Light", "sun"], ["dark", "Dark", "moon"]]} />
        </div>

        <Eye />

        <h2>Another engine</h2>
        <p class="sub">Already running Colibri, LM Studio, Ollama or another server with an OpenAI-compatible address? The agent can use it. Only engines on this computer are accepted, so your code stays here. The refusal switch needs the built-in engine.</p>
        <div class="set" style="align-items: end">
          <div class="about" style="display: grid; grid-template-columns: 1fr 1fr; gap: 10px">
            <label>Address<input class="field mono" style="width: 100%; max-width: none; margin-top: 5px" placeholder="http://127.0.0.1:1234" value={url()} onInput={(e) => setUrl(e.currentTarget.value)} /></label>
            <label>Model<input class="field mono" style="width: 100%; max-width: none; margin-top: 5px" placeholder="The first it offers" value={model()} onInput={(e) => setModel(e.currentTarget.value)} /></label>
          </div>
          <button class="btn" disabled={!changed()} onClick={connect}>{url().trim() || !s().engine_url ? "Connect" : "Use the built-in engine"}</button>
        </div>

        <h2>About</h2>
        <div class="set">
          <div class="about"><div>Your data</div><p>Sessions, file versions, models and logs are in <span class="mono selectable">{app.status?.home}</span>. Nothing is sent anywhere, and there is no account.</p></div>
        </div>
        <Show when={import.meta.env.DEV}><p class="dim">Development build</p></Show>
      </div>
    </div>
  );
}

type Switch = Exclude<{ [K in keyof C.Effects]: C.Effects[K] extends boolean ? K : never }[keyof C.Effects], "on">;
const switches: [Switch, string, string][] = [
  ["theme", "Terminal look", "Font, colours and prompt of a terminal, in the main part of the window."],
  ["line", "Status line", "What the agent is doing right now, and its last step as a command."],
  ["eye", "The eye", "It lives in the margin, behind the text. Without enough room it moves into the status line."],
  ["scan", "Reads your request", "It goes through your words when they arrive."],
  ["track", "Follows the work", "It follows the answer, the output of commands and the files it changes."],
  ["idle", "A life of its own", "It blinks, glances around, follows your pointer, dozes off, and leaves when you read."],
  ["reveal", "Words settle in", "New words appear out of loose characters. The text is there from the start."],
  ["calm", "Low motion", "Poses instead of movements. Always so when Windows is set to show no animations."],
];

/** The optional package with the eye. Without it nothing of it is in the app but this section. */
function Eye() {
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
  return (
    <Show when={pack()}>
      {(p) => (
        <>
          <h2>Eye and terminal look</h2>
          <p class="sub">An optional package. An eye made of the characters it reads shows what the agent is really doing. It never covers anything, and at rest it draws nothing but a blink.</p>
          <Show when={p().installed} fallback={
            <div style="display: flex; gap: 12px; align-items: center; margin-top: 8px">
              <button class="btn main" disabled={busy()} onClick={install}><Show when={busy()}><Pulse /></Show>Install</button>
              <span class="dim">{Math.round(p().size / 1024)} KB, comes with the app. You can remove it at any time.</span>
            </div>
          }>
            <div class="set">
              <div class="about"><div>Everything in this package</div><p>Off: the app looks and works as if it were not installed.</p></div>
              <Toggle on={fx().on} label="Eye and terminal look" onChange={(on) => void change({ on })} />
            </div>
            <Show when={fx().on}>
              <For each={switches}>
                {([key, name, about]) => (
                  <div class="set">
                    <div class="about"><div>{name}</div><p>{about}</p></div>
                    <Show when={key === "eye" && fx().eye}><Choice label="Size of the eye" value={String(fx().size)} onChange={(v) => void change({ size: Number(v) })} options={[["1", "Small"], ["2", "Medium"], ["3", "Large"]]} /></Show>
                    <Toggle on={fx()[key]} label={name} disabled={(key === "scan" || key === "track" || key === "idle") && !fx().eye} onChange={(on) => void change({ [key]: on })} />
                  </div>
                )}
              </For>
            </Show>
            <button class="btn quiet" style="margin: 6px 0 0 -9px" onClick={remove}>Remove the package</button>
          </Show>
        </>
      )}
    </Show>
  );
}
