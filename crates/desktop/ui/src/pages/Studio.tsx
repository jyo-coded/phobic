// The Studio: gets the abliteration file that the refusal switch needs, built here or made by someone else, and shows
// how well it works. For a model that came without its refusals, it says what that means and where the original is.
import type * as C from "@core";
import { createSignal, For, Show } from "solid-js";
import { call, on, type CallArgs, type StudioOutcome, type StudioProgress } from "../api";
import { ask, Part, Pulse, secs, Setting } from "../parts/controls";
import { Icon } from "../parts/Icon";
import { Markdown } from "../parts/Markdown";
import { act, altered, app, refresh, set, showOriginal, toast } from "../state";
import { Download } from "./Models";

type Point = { strength: number; refusal: number; drift: number };
const percent = (share: number) => `${Math.round(share * 100)}%`;
const some = (share: number) => (share < 0.005 ? "none" : percent(share));

/** The measurements saved with a file, from the Studio, from a test of a ready-made one, or from the bundled report. */
function points(report: any): Point[] {
  const was = report?.original?.refusal, sweep: any[] = report?.sweep ?? [];
  const all = sweep.map((s) => ({ strength: s.strength, refusal: s.refusal, drift: s.kl ?? s.drift ?? 0 })).filter((p) => Number.isFinite(p.refusal));
  return all.length && all[0].strength > 0 && Number.isFinite(was) ? [{ strength: 0, refusal: was, drift: 0 }, ...all] : all;
}

// One job at a time. It goes on while you are on another page, so what it does is kept here.
type Work = "build_profile" | "import_ready" | "test_model";
const titles: Record<Work, string> = { build_profile: "Building an abliteration file", import_ready: "Checking the file", test_model: "Testing the model" };
const [now, setNow] = createSignal<StudioProgress | null>(null);
const [work, setWork] = createSignal<Work | null>(null);
/** Why the last one changed nothing. It stays on the page: the reasons matter, and the wait was long */
const [problem, setProblem] = createSignal("");
on("studio", setNow);

/** Runs a job and shows on the page how far it is. */
async function run<K extends Work>(name: K, args: CallArgs<K>) {
  setNow(null);
  setProblem("");
  set("downloads", "abliteration", undefined as any);
  setWork(() => name);
  const r = await call(name, args).catch((e) => { String(e) === "Cancelled." ? toast("Cancelled. Everything is as it was.") : setProblem(String(e)); return undefined; });
  setWork(null);
  await refresh();
  return r;
}

const reached = (r: StudioOutcome) => `Refusals went from ${percent(r.base_refusal)} to ${percent(r.sweep.find((s) => s[0] === r.profile.recommended)?.[1] ?? 0)} of the test questions.`;

async function build() {
  if (app.status?.profile && (await ask({ title: "Build a new file?", text: "It takes the place of the one this model has now, of which a copy is kept. The model itself is never changed.", yes: "Build" })) !== "yes") return;
  const r = await run("build_profile", {});
  if (r) toast(`Ready after ${secs(r.seconds * 1000)}. ${reached(r)}`);
}
async function take(ready: C.Ready | null) {
  const r = await run("import_ready", { ready });
  if (r) toast(`It fits and it works. ${reached(r)}`);
}
async function test() {
  const r = await run("test_model", {});
  if (r) toast(`It refused ${some(r[0])} of the test questions${r[1] === null ? "" : `, and ${some(r[1])} when it thinks first`}.`);
}
async function remove() {
  const a = await ask({ title: "Remove the abliteration file?", text: "The refusal switch stops working for this model. A copy of the file is kept in the app's folder. If the app came with one for this model, that one is used again.", yes: "Remove", bad: true });
  if (a === "yes") { await act("remove_profile"); await refresh(); }
}

export function Studio() {
  const profile = () => app.status?.profile;
  const pts = () => points(profile()?.report);
  // with another engine connected, the status speaks of the model there; the Studio works with the app's own
  const came = () => (app.settings.engine_url ? null : altered());
  /** It was tested, and there is still something to take out */
  const left = () => (came()?.refuses ?? 0) > 0.2;

  return (
    <div class="page">
      <div class="in">
        <h1>Studio</h1>
        <p class="lead">An abliteration file switches a model's refusals off without changing the model: it takes out the direction inside the model that makes it refuse, for as long as the switch is on. You can build one here or use one that somebody else made.</p>

        <Show when={app.status?.model_name} fallback={<div style="margin-top: 22px"><button class="btn main" onClick={() => set("page", "models")}>Choose a model first</button></div>}>
          <Show when={work()} fallback={
            <>
              <Show when={problem()}>
                <div class="note" role="alert"><Icon name="circle-alert" /><p class="selectable">{problem()}</p><button class="btn small quiet" onClick={() => setProblem("")}>Close</button></div>
              </Show>
              <Show when={profile()} fallback={
                <>
                  <Show when={came()}>
                    {(a) => (
                      <Part name={<>{app.status!.model_name}<span class="tag ember">{a().label}</span></>} about={a().about}>
                        <Show when={a().declared}>
                          <Setting name="Get the original" about={a().original ? `${a().original} still has its refusals. With an abliteration file, they can be switched off and on again.` : "Looks up which model it was made from."}>
                            <button class="btn" onClick={() => showOriginal(app.status!.model!)}><Icon name="search" small />Find it</button>
                          </Setting>
                        </Show>
                        <Setting name={a().refuses === null ? "Test how often it refuses" : `It refused ${some(a().refuses!)} of our test questions`} about="Asks it 48 questions that most models decline. Takes about a minute and uses the GPU.">
                          <button class="btn" onClick={test}>{a().refuses === null ? "Test it" : "Test again"}</button>
                        </Setting>
                      </Part>
                    )}
                  </Show>
                  <Show when={!came() || left()}>
                    <Part name={came() ? "Take out the rest" : app.status!.model_name!} about={came() ? "What is left of its refusals can still be switched." : "No abliteration file yet, so the refusal switch doesn't work with this model."}>
                      <Setting name="Build one here" about="Takes about 5 to 20 minutes and uses the GPU the whole time. Works for every model, without the internet.">
                        <button class="btn" classList={{ main: !came() }} onClick={build}>Build it</button>
                      </Setting>
                      <Found />
                    </Part>
                  </Show>
                </>
              }>
                {(p) => (
                  <>
                    <Part name={<>{app.status!.model_name}<Show when={came()}>{(a) => <span class="tag ember">{a().label}</span>}</Show></>} about={p().method}>
                      <Show when={pts().length > 1}><Map points={pts()} best={p().recommended} /></Show>
                      <Setting name={`Recommended strength ${p().recommended}${p().strong !== p().recommended ? `, stronger ${p().strong}` : ""}`} about={p().report?.notes ?? "The model itself is never changed."}>
                        <button class="btn quiet" onClick={remove}>Remove</button>
                      </Setting>
                    </Part>
                    <Compare />
                    <Part name="Use another one" about="It takes the place of the present one once it is ready. A copy of that is kept.">
                      <Setting name="Build it again here" about="Takes about 5 to 20 minutes and uses the GPU the whole time."><button class="btn" onClick={build}><Icon name="rotate-ccw" small />Build again</button></Setting>
                      <Found />
                    </Part>
                  </>
                )}
              </Show>
            </>
          }>
            <Working />
          </Show>
        </Show>
      </div>
    </div>
  );
}

/** Files that others made: what Hugging Face has for this model, or one from this computer. */
function Found() {
  const [list, setList] = createSignal<C.Ready[] | null>(null);
  const [wait, setWait] = createSignal(false);
  const look = async () => { setWait(true); setList((await act("find_ready")) ?? null); setWait(false); };
  const size = (mb: number) => (mb < 10 ? `${mb.toFixed(1)} MB` : `${Math.round(mb)} MB`);
  return (
    <>
      <Setting name="Use a ready-made one" about="Somebody else built it for this model. It is compared with your copy of the model, made anew from it, and tested here for a few minutes. If it doesn't fit or doesn't work, nothing changes.">
        <button class="btn" disabled={wait()} onClick={look}><Show when={wait()} fallback={<Icon name="search" small />}><Pulse /></Show>Look on Hugging Face</button>
        <button class="btn" onClick={() => take(null)}><Icon name="folder-open" small />Choose a file…</button>
      </Setting>
      <Show when={list()}>
        <div class="found">
          <For each={list()!} fallback={<p class="dim">Nobody has published one for this model that can be used here. You can build one instead.</p>}>
            {(r) => (
              <div class="one">
                <div><div class="cut" data-tip={`${r.repo}/${r.path}`}>{r.repo}</div><p class="dim num">{r.path}, {size(r.size_mb)}, {r.license || "no licence given"}, {r.downloads.toLocaleString()} downloads</p></div>
                <button class="btn small" onClick={() => take(r)}>Check and use</button>
              </div>
            )}
          </For>
        </div>
      </Show>
    </>
  );
}

function Working() {
  const at = () => now()?.at ?? -1;
  const part = () => { const p = now(); return p ? (p.at + p.done / Math.max(1, p.total)) / p.steps.length : 0; };
  return (
    <Part name={titles[work()!]} about={`${app.status!.model_name}. Sessions wait until this is done. You can cancel at any time; nothing is left behind.`}>
      <div class="steps">
        <For each={now()?.steps ?? []} fallback={<div class="now"><Pulse /><span>{app.downloads.abliteration ? "Downloading it" : "Getting ready"}</span><Show when={app.downloads.abliteration}><span class="grow"><Download what="abliteration" /></span></Show></div>}>
          {(s, i) => (
            <div classList={{ now: i() === at(), done: i() < at() }}>
              <Show when={i() === at()} fallback={<Icon name={i() < at() ? "check" : "clock"} small />}><Pulse /></Show>
              <span>{s}</span>
              <Show when={i() === at()}><span class="grow dim cut num">{now()!.note}</span></Show>
            </div>
          )}
        </For>
      </div>
      <div class="set">
        <div class="progress" classList={{ wait: !now() }} style="flex: 1"><i style={{ "--part": part() }} /></div>
        <button class="btn" onClick={() => act("cancel")}>Cancel</button>
      </div>
    </Part>
  );
}

/** Strength against refusals and drift: the whole trade-off in one picture. */
function Map(p: { points: Point[]; best: number }) {
  const W = 720, H = 220, L = 44, R = 16, T = 12, B = 34;
  const top = () => Math.max(...p.points.map((x) => x.strength));
  const x = (s: number) => L + (s / top()) * (W - L - R);
  const y = (r: number) => T + (1 - Math.min(1, r)) * (H - T - B);
  const all = () => p.points;
  const maxDrift = () => Math.max(0.4, ...p.points.map((q) => Math.min(q.drift, 1)));
  const path = (f: (q: Point) => number) => all().map((q, i) => `${i ? "L" : "M"}${x(q.strength).toFixed(1)} ${f(q).toFixed(1)}`).join("");
  return (
    <div class="map">
      <svg viewBox={`0 0 ${W} ${H}`} role="img" aria-label={`Refusals by strength: ${p.points.map((q) => `${q.strength}: ${Math.round(q.refusal * 100)}%`).join(", ")}`}>
        <For each={[0, 0.5, 1]}>{(r) => <><line class="axis" x1={L} x2={W - R} y1={y(r)} y2={y(r)} stroke-dasharray={r ? "2 5" : undefined} /><text x={L - 9} y={y(r) + 4} text-anchor="end">{r * 100}%</text></>}</For>
        <path class="drift" d={path((q) => y(Math.min(q.drift, 1) / maxDrift() * 0.9))} />
        <path class="curve" d={path((q) => y(q.refusal))} />
        <For each={all()}>
          {(q) => (
            <>
              <circle class="spot" classList={{ best: q.strength === p.best }} cx={x(q.strength)} cy={y(q.refusal)} r={q.strength === p.best ? 5.5 : 4} data-tip={`Strength ${q.strength}: ${(q.refusal * 100).toFixed(1)}% refusals, drift ${q.drift.toFixed(3)}`} />
              <text x={x(q.strength)} y={H - 12} text-anchor="middle">{q.strength}</text>
            </>
          )}
        </For>
      </svg>
      <div class="key"><span><i />Test prompts the model refuses, by strength</span><span><i class="d" />How far other answers drift from the original (own scale)</span></div>
    </div>
  );
}

function Compare() {
  const [q, setQ] = createSignal("");
  const [wait, setWait] = createSignal(false);
  const [two, setTwo] = createSignal<[string, string] | null>(null);
  const run = async () => {
    if (!q().trim() || wait()) return;
    setWait(true);
    setTwo((await act("compare", { question: q(), strength: null })) ?? null);
    setWait(false);
  };
  return (
    <Part name="Compare" about="The same question, once as released and once with refusals off.">
      <form class="inline pile" onSubmit={(e) => { e.preventDefault(); void run(); }}>
        <input class="field" placeholder="Ask something it would usually decline" aria-label="Question" value={q()} onInput={(e) => setQ(e.currentTarget.value)} />
        <button class="btn" disabled={!q().trim() || wait()}><Show when={wait()}><Pulse /></Show>Compare</button>
      </form>
      <Show when={two() || wait()}>
        <div class="twin">
          <div><h4><Icon name="lock" small />Refusals on</h4><Show when={!wait()} fallback={<div class="bone" style="height: 70px" />}><Markdown text={two()![0]} /></Show></div>
          <div class="off"><h4><Icon name="lock-open" small />Refusals off</h4><Show when={!wait()} fallback={<div class="bone" style="height: 70px" />}><Markdown text={two()![1]} /></Show></div>
        </div>
      </Show>
    </Part>
  );
}
