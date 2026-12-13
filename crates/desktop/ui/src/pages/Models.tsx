// Models: the ones that suit this computer, your own files, and search on Hugging Face.
import type * as C from "@core";
import { createResource, createSignal, For, onMount, Show } from "solid-js";
import { call } from "../api";
import { ask, gb, Part, Pulse, Setting } from "../parts/controls";
import { Icon } from "../parts/Icon";
import { act, app, original, refresh, set, setOriginal, showOriginal, toast } from "../state";

const places: Record<C.Placement, string> = { gpu: "Fits on your GPU", experts: "GPU and RAM together", split: "Partly in RAM, slower", cpu: "On the CPU, slow" };

export function Download(p: { what: string }) {
  const d = () => app.downloads[p.what];
  const part = () => (d()?.total ? d()!.done / d()!.total! : 0);
  const size = () => { const { done, total } = d()!, [by, unit] = total! < 1e8 ? [1e6, "MB"] : [1e9, "GB"]; return `${(done / by).toFixed(unit === "MB" ? 1 : 2)} of ${(total! / by).toFixed(unit === "MB" ? 1 : 2)} ${unit}`; };
  return (
    <div class="download">
      <div class="progress" classList={{ wait: !d() }}><i style={{ "--part": part() }} /></div>
      <span class="dim num">{d()?.total ? size() : "Starting…"}</span>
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
    <div class="model" classList={{ used: p.m.in_use }}>
      <h3>
        {p.m.name}
        <Show when={p.m.in_use}><span class="tag ok">In use</span></Show>
        <Show when={p.m.recommended && !p.m.in_use}><span class="tag">Best for this computer</span></Show>
        <Show when={p.m.has_profile}><span class="tag ember">Refusal switch ready</span></Show>
        <Show when={p.m.altered}>{(a) => <span class="tag ember" data-tip={a().about}>{a().label}</span>}</Show>
      </h3>
      <div class="facts num">
        <span classList={{ warn: !p.m.placement }}><Icon name="cpu" small />{p.m.placement ? places[p.m.placement] : "Needs more memory than this computer has"}</span>
        <span><Icon name="hard-drive" small />{gb(p.m.size_mb)}</span>
        <Show when={p.m.speed >= 1 && p.m.placement}><span><Icon name="gauge" small />about {Math.round(p.m.speed)} tokens per second</span></Show>
        <Show when={p.m.license}><span><Icon name="file-text" small />{p.m.license}</span></Show>
      </div>
      <Show when={p.m.note || !p.m.tested && !p.m.yours || !p.m.fits_disk && !p.m.installed}>
        <p>{[p.m.note, !p.m.tested && !p.m.yours && "Not tested by us yet.", !p.m.fits_disk && !p.m.installed && "Not enough free disk space."].filter(Boolean).join(" ")}</p>
      </Show>
      <div class="do">
        <Show when={getting() === p.m.id} fallback={
          <Show when={p.m.installed} fallback={<button class="btn" disabled={!!getting() || !p.m.placement || !p.m.fits_disk} onClick={() => install(p.m)}><Icon name="download" small />Download</button>}>
            <Show when={p.m.altered?.declared}><button class="btn quiet" onClick={() => showOriginal(p.m.id)}>Get the original</button></Show>
            <Show when={!p.m.in_use}><button class="btn" onClick={() => use(p.m)}>Use</button></Show>
            <button class="icon" aria-label={`Remove ${p.m.name}`} data-tip="Remove" onClick={() => remove(p.m)}><Icon name="trash-2" small /></button>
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
        <Show when={original()}>
          {(o) => <Original name={models()?.find((m) => m.id === o().id)?.name ?? "this model"} found={o().found} listed={models()?.find((m) => m.id === o().found?.listed)} getting={getting()} get={get} install={install} use={use} />}
        </Show>
        <div class="card" style="margin-top: 22px">
          <Show when={models()} fallback={<For each={[1, 2, 3]}>{() => <div class="model"><div class="bone" style="height: 46px" /></div>}</For>}>
            <For each={models()}>{(m) => <Row m={m} />}</For>
          </Show>
          <Setting name="Use a model file you already have" about="Any language model in GGUF format. It stays where it is."><button class="btn" onClick={add}><Icon name="folder-open" small />Choose a file…</button></Setting>
        </div>
        <Search getting={getting()} get={get} />
      </div>
    </div>
  );
}

type Get = (key: string, work: () => Promise<unknown>) => Promise<boolean>;

/** The unaltered model that one of yours was made from: from our own list if it is there, or copies of it. */
function Original(p: { name: string; found: C.Original | null; listed?: C.LibraryModel; getting: string; get: Get; install: (m: C.LibraryModel) => Promise<boolean>; use: (m: C.LibraryModel) => Promise<void> }) {
  let el!: HTMLDivElement;
  onMount(() => el.scrollIntoView({ block: "start", behavior: "smooth" }));
  return (
    <div ref={el} class="origin">
      <Part name={`The original of ${p.name}`} side={<button class="btn small quiet" onClick={() => setOriginal(null)}>Close</button>}
        about={p.found ? `It was made from ${p.found.name}, which still has its refusals. With an abliteration file, they can be switched off and on again.` : "Looking on Hugging Face…"}>
        <Show when={p.found} fallback={<div class="pile"><div class="bone" style="height: 44px" /></div>}>
          <Show when={p.listed}>
            {(m) => (
              <Setting name={m().name} about={`From our own list${m().has_profile ? ", with a tested refusal switch" : ""}. ${gb(m().size_mb)}${m().placement ? "" : ", but it needs more memory than this computer has"}.`}>
                <Show when={m().installed} fallback={
                  <Show when={p.getting === m().id} fallback={<button class="btn main" disabled={!!p.getting || !m().placement || !m().fits_disk} onClick={() => p.install(m())}><Icon name="download" small />Download</button>}><Download what={m().id} /></Show>
                }><button class="btn" disabled={m().in_use} onClick={() => p.use(m())}>{m().in_use ? "In use" : "Use"}</button></Show>
              </Setting>
            )}
          </Show>
          <Repos list={p.found!.copies} none={p.listed ? "" : "Nobody offers a copy of it that this app can use."} getting={p.getting} get={p.get} />
        </Show>
      </Part>
    </div>
  );
}

function Search(p: { getting: string; get: Get }) {
  const [words, setWords] = createSignal("");
  const [repos, setRepos] = createSignal<C.HubRepo[] | null>(null);
  const [wait, setWait] = createSignal(false);
  const search = async () => { setWait(true); setRepos((await act("hub_search", { words: words() })) ?? null); setWait(false); };
  return (
    <Part name="Find more on Hugging Face" about="Only your search words are sent there. Files are checked against their published fingerprint. A model's licence and quality are up to its author.">
      <form class="inline pile" onSubmit={(e) => { e.preventDefault(); if (words().trim()) void search(); }}>
        <input class="field" placeholder="For example: qwen coder" aria-label="Search words" value={words()} onInput={(e) => setWords(e.currentTarget.value)} />
        <button class="btn" disabled={!words().trim() || wait()}><Show when={wait()}><Pulse /></Show>Search</button>
      </form>
      <Show when={repos()}><Repos list={repos()!} none="Nothing found." getting={p.getting} get={p.get} /></Show>
    </Part>
  );
}

/** Repositories on Hugging Face; each opens to its files. */
function Repos(p: { list: C.HubRepo[]; none: string; getting: string; get: Get }) {
  const [open, setOpen] = createSignal<C.HubRepo | null>(null);
  const [files, setFiles] = createSignal<C.HubFile[] | null>(null);
  const look = async (r: C.HubRepo) => { if (open()?.id === r.id) return setOpen(null); setOpen(r); setFiles(null); const f = (await act("hub_files", { repo: r.id })) ?? []; if (open()?.id === r.id) setFiles(f); };
  return (
    <For each={p.list} fallback={<Show when={p.none}><div class="empty">{p.none}</div></Show>}>
      {(r) => (
        <div class="repo" classList={{ open: open()?.id === r.id }}>
          <button aria-expanded={open()?.id === r.id} onClick={() => look(r)}>
            <Icon name="chevron-right" small class="chev" /><span class="cut name">{r.id}</span>
            <Show when={r.altered}><span class="tag ember">Refusals removed</span></Show>
            <span class="dim">{r.license || "no licence given"}</span><span class="dim num">{r.downloads.toLocaleString()} downloads</span>
          </button>
          <Show when={open()?.id === r.id}>
            <Show when={!r.gated} fallback={<p class="files">The author wants you to accept terms on huggingface.co first, so it can't be downloaded from here.</p>}>
              <Show when={files()} fallback={<div class="files"><div class="bone" style="height: 60px" /></div>}>
                <div class="files">
                  <Show when={r.altered && files()!.length}><p class="warned">Refusals were taken out of this model for good: the switch can't bring them back. If you want to be able to switch, get the original instead.</p></Show>
                  <For each={files()!} fallback={<p>This repository has no single-file models.</p>}>
                    {(f) => (
                      <div class="one">
                        <span class="mono cut">{f.path}</span>
                        <span class="dim num">{gb(f.size_mb)}, {f.placement ? (f.fits_disk ? places[f.placement].toLowerCase() : "not enough free disk space") : "too big"}</span>
                        <Show when={p.getting === f.path} fallback={
                          <button class="btn small" disabled={!!p.getting || !f.placement || !f.fits_disk}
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
  );
}
