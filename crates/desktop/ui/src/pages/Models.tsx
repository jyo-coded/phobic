// Models: the ones that suit this computer, your own files, and search on Hugging Face.
import type * as C from "@core";
import { createResource, createSignal, For, Show } from "solid-js";
import { call } from "../api";
import { ask, gb, Pulse } from "../parts/controls";
import { Icon } from "../parts/Icon";
import { act, app, refresh, set, toast } from "../state";

const places: Record<C.Placement, string> = { gpu: "Fits on your GPU", experts: "GPU and RAM together", split: "Partly in RAM, slower", cpu: "On the CPU, slow" };

export function Download(p: { what: string }) {
  const d = () => app.downloads[p.what];
  const part = () => (d()?.total ? d()!.done / d()!.total! : 0);
  return (
    <div style="display: grid; gap: 5px">
      <div class="progress" classList={{ wait: !d() }}><i style={{ "--part": part() }} /></div>
      <span class="dim num" style="font-size: 12px">{d()?.total ? `${(d()!.done / 1e9).toFixed(2)} of ${(d()!.total! / 1e9).toFixed(2)} GB` : "Starting…"}</span>
    </div>
  );
}

export function Models() {
  const [models, { refetch }] = createResource(() => call("models", {}).catch((e) => { toast(String(e), { bad: true }); return [] as C.LibraryModel[]; }));
  const [hw] = createResource(() => call("hardware", { fresh: false }).catch(() => null));
  const [getting, setGetting] = createSignal("");

  const again = async () => { await refetch(); await refresh(); };
  const get = async (key: string, work: () => Promise<unknown>) => {
    setGetting(key);
    set("downloads", key, undefined as any);
    const ok = (await work()) !== undefined;
    setGetting("");
    await again();
    return ok;
  };
  const install = (m: C.LibraryModel) => get(m.id, async () => {
    if (!app.status?.engine_installed && (await act("install_engine")) === undefined && !(await call("overview", {})).status.engine_installed) return undefined;
    const done = await call("install_model", { id: m.id }).then(() => true, (e) => { toast(String(e), { bad: String(e) !== "Cancelled." }); return undefined; });
    if (done) toast(`${m.name} is ready.`);
    return done;
  });
  const use = async (m: C.LibraryModel) => { await act("choose_model", { id: m.id }); await again(); toast(`${m.name} is used from now on.`); };
  const remove = async (m: C.LibraryModel) => {
    const a = await ask({ title: `Remove ${m.name}?`, text: m.yours && !m.source ? "It is taken off the list. Your file stays where it is." : `The file is deleted and ${gb(m.size_mb)} become free. You can download it again at any time.`, yes: "Remove", bad: true });
    if (a === "yes") { await act("remove_model", { id: m.id }); await again(); }
  };
  const add = async () => { const id = await act("add_model_file"); if (id) { await again(); toast("Added. It stays where it is."); } };

  const Row = (p: { m: C.LibraryModel }) => (
    <div class="model">
      <h3>
        {p.m.name}
        <Show when={p.m.in_use}><span class="tag ok">In use</span></Show>
        <Show when={p.m.recommended && !p.m.in_use}><span class="tag">Best for this computer</span></Show>
        <Show when={p.m.has_profile}><span class="tag ember">Refusal switch ready</span></Show>
      </h3>
      <p>
        {p.m.placement ? places[p.m.placement] : "Needs more memory than this computer has"}, {gb(p.m.size_mb)}{p.m.speed >= 1 && p.m.placement ? `, about ${Math.round(p.m.speed)} tokens per second` : ""}. {p.m.note}{p.m.tested ? "" : p.m.yours ? "" : " Not tested by us yet."}{p.m.license ? ` ${p.m.license}.` : ""}
      </p>
      <div class="do">
        <Show when={getting() === p.m.id} fallback={
          <Show when={p.m.installed} fallback={<button class="btn" disabled={!!getting() || !p.m.placement || !p.m.fits_disk} title={p.m.fits_disk ? undefined : "Not enough free disk space"} onClick={() => install(p.m)}><Icon name="download" small />Download</button>}>
            <Show when={!p.m.in_use}><button class="btn" onClick={() => use(p.m)}>Use</button></Show>
            <button class="icon" aria-label={`Remove ${p.m.name}`} title="Remove" onClick={() => remove(p.m)}><Icon name="trash-2" small /></button>
          </Show>
        }>
          <Download what={p.m.id} /><button class="btn small quiet" onClick={() => act("cancel")}>Cancel</button>
        </Show>
      </div>
    </div>
  );

  return (
    <div class="page">
      <div class="in">
        <h1>Models</h1>
        <p class="lead">
          <Show when={hw()} fallback="Looking at this computer…">
            {(h) => {
              const g = () => h().gpus.find((g) => !g.integrated) ?? h().gpus[0];
              return <>{g() ? `${g().name} with ${gb(g().vram_mb)}, ` : "No separate GPU, "}{gb(h().ram_mb)} of RAM, {gb(h().disk_free_mb)} free on disk. The list starts with what runs best here.</>;
            }}
          </Show>
        </p>
        <div style="margin-top: 18px">
          <Show when={models()} fallback={<For each={[1, 2, 3]}>{() => <div class="bone" style="height: 52px; margin: 12px 0" />}</For>}>
            <For each={models()}>{(m) => <Row m={m} />}</For>
          </Show>
        </div>
        <div class="set"><div class="about"><div>Use a model file you already have</div><p>Any language model in GGUF format. It stays where it is.</p></div><button class="btn" onClick={add}>Choose a file…</button></div>
        <Search getting={getting()} get={get} />
      </div>
    </div>
  );
}

function Search(p: { getting: string; get: (key: string, work: () => Promise<unknown>) => Promise<boolean> }) {
  const [words, setWords] = createSignal("");
  const [repos, setRepos] = createSignal<C.HubRepo[] | null>(null);
  const [open, setOpen] = createSignal<C.HubRepo | null>(null);
  const [files, setFiles] = createSignal<C.HubFile[] | null>(null);
  const [wait, setWait] = createSignal(false);
  const search = async () => { setWait(true); setOpen(null); setRepos((await act("hub_search", { words: words() })) ?? null); setWait(false); };
  const look = async (r: C.HubRepo) => { if (open()?.id === r.id) return setOpen(null); setOpen(r); setFiles(null); setFiles((await act("hub_files", { repo: r.id })) ?? []); };
  return (
    <>
      <h2>Find more on Hugging Face</h2>
      <p class="sub">Only your search words are sent there. Files are checked against their published fingerprint. A model's licence and quality are up to its author.</p>
      <form class="addsite" onSubmit={(e) => { e.preventDefault(); if (words().trim()) void search(); }}>
        <input class="field" placeholder="For example: qwen coder" aria-label="Search words" value={words()} onInput={(e) => setWords(e.currentTarget.value)} />
        <button class="btn" disabled={!words().trim() || wait()}><Show when={wait()}><Pulse /></Show>Search</button>
      </form>
      <div style="margin-top: 12px">
        <For each={repos() ?? []} fallback={<Show when={repos()}><div class="empty">Nothing found.</div></Show>}>
          {(r) => (
            <div class="model" style="display: block">
              <button style="display: flex; gap: 10px; width: 100%; align-items: center" aria-expanded={open()?.id === r.id} onClick={() => look(r)}>
                <Icon name={open()?.id === r.id ? "chevron-down" : "chevron-right"} small /><span class="cut" style="flex: 1; font-weight: 500">{r.id}</span>
                <span class="dim">{r.license || "no licence given"}</span><span class="dim num">{r.downloads.toLocaleString()} downloads</span>
              </button>
              <Show when={open()?.id === r.id}>
                <Show when={!r.gated} fallback={<p style="padding: 8px 24px">The author wants you to accept terms on huggingface.co first, so it can't be downloaded from here.</p>}>
                  <Show when={files()} fallback={<div class="bone" style="height: 60px; margin: 10px 24px" />}>
                    <div style="padding: 6px 0 4px 24px">
                      <For each={files()!} fallback={<p>This repository has no single-file models.</p>}>
                        {(f) => (
                          <div style="display: flex; align-items: center; gap: 14px; min-height: 36px">
                            <span class="mono cut" style="flex: 1">{f.path}</span>
                            <span class="dim">{gb(f.size_mb)}, {f.placement ? places[f.placement].toLowerCase() : "too big"}</span>
                            <Show when={p.getting === f.path} fallback={
                              <button class="btn small" disabled={!!p.getting || !f.placement || !f.fits_disk} title={f.fits_disk ? undefined : "Not enough free disk space"}
                                onClick={() => p.get(f.path, () => act("hub_install", { repo: r.id, file: f, license: r.license })).then((ok) => ok && toast("Downloaded. Choose “Use” in the list above to switch to it."))}>Download</button>
                            }><Download what={f.path} /><button class="btn small quiet" onClick={() => act("cancel")}>Cancel</button></Show>
                          </div>
                        )}
                      </For>
                    </div>
                  </Show>
                </Show>
              </Show>
            </div>
          )}
        </For>
      </div>
    </>
  );
}
