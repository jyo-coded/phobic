import { createSignal, Show } from "solid-js";
import { permissions } from "../parts/Composer";
import { Choice, Toggle } from "../parts/controls";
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
