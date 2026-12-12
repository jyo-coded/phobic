// The Studio: measures where a model's refusals live, builds the profile that switches them off, and shows how well it
// works.
import { createSignal, For, Show } from "solid-js";
import { on, type StudioProgress } from "../api";
import { ask, Pulse, secs } from "../parts/controls";
import { Icon } from "../parts/Icon";
import { Markdown } from "../parts/Markdown";
import { act, app, refresh, set, toast } from "../state";

type Point = { strength: number; refusal: number; drift: number };

/** The measurements saved with a profile, from the Studio or from the bundled report. */
function points(report: any): Point[] {
  const sweep: any[] = report?.sweep ?? [];
  return sweep.map((s) => ({ strength: s.strength, refusal: s.refusal, drift: s.kl ?? s.drift ?? 0 })).filter((p) => Number.isFinite(p.refusal));
}

const stages = ["Preparing prompts", "Reading the model's internals", "Writing candidate adapters", "Testing candidates", "Choosing the strength"];
const [now, setNow] = createSignal<StudioProgress | null>(null);
const [started, setStarted] = createSignal(0);
on("studio", setNow);

export function Studio() {
  const profile = () => app.status?.profile;
  const pts = () => points(profile()?.report);
  const building = () => started() > 0;

  const build = async () => {
    if (profile()) {
      const a = await ask({ title: "Build a new profile?", text: "It replaces the one this model has now. The model file itself is never changed.", yes: "Build" });
      if (a !== "yes") return;
    }
    setNow(null);
    setStarted(Date.now());
    const r = await act("build_profile");
    setStarted(0);
    if (r) { toast(`Profile ready after ${secs(r.seconds * 1000)}. Refusals went from ${Math.round(r.base_refusal * 100)}% to ${Math.round((r.sweep.find((s) => s[0] === r.profile.recommended)?.[1] ?? 0) * 100)}%.`); await refresh(); }
  };

  return (
    <div class="page">
      <div class="in">
        <h1>Studio</h1>
        <p class="lead">A profile switches a model's refusals off without changing the model. The Studio finds the direction inside the model that makes it refuse, and builds a small add-on that takes it out. Everything happens on this computer.</p>

        <Show when={app.status?.model_name} fallback={<div style="margin-top: 22px"><button class="btn main" onClick={() => set("page", "models")}>Choose a model first</button></div>}>
          <h2>{app.status!.model_name}</h2>
          <Show when={building()} fallback={
            <Show when={profile()} fallback={
              <>
                <p class="sub">This model has no profile yet. Building one takes about 5 to 20 minutes and uses the GPU the whole time.</p>
                <button class="btn main" style="margin-top: 8px" onClick={build}>Build a profile</button>
              </>
            }>
              {(p) => (
                <>
                  <p class="sub">{p().method}</p>
                  <Show when={pts().length > 1}><Map points={pts()} best={p().recommended} strong={p().strong} /></Show>
                  <Show when={p().report?.notes}><p class="dim" style="margin-top: 12px; max-width: 70ch; line-height: 1.55">{p().report.notes}</p></Show>
                  <div style="display: flex; gap: 8px; margin-top: 14px"><button class="btn" onClick={build}><Icon name="rotate-ccw" small />Build again</button></div>
                  <Compare />
                </>
              )}
            </Show>
          }>
            <Building />
          </Show>
        </Show>
      </div>
    </div>
  );
}

function Building() {
  const at = () => stages.indexOf(now()?.stage ?? stages[0]);
  return (
    <>
      <p class="sub">Sessions wait until this is done. You can cancel at any time; nothing is left behind.</p>
      <div class="steps">
        <For each={stages}>
          {(s, i) => (
            <div classList={{ now: i() === at(), done: i() < at() }}>
              <Show when={i() === at()} fallback={<Icon name={i() < at() ? "check" : "clock"} small />}><Pulse /></Show>
              <span>{s}</span>
              <Show when={i() === at() && now()}><span class="grow dim cut">{now()!.note}</span></Show>
            </div>
          )}
        </For>
      </div>
      <div class="progress" classList={{ wait: !now() }} style="margin: 16px 0"><i style={{ width: `${((Math.max(0, at()) + (now() ? now()!.done / Math.max(1, now()!.total) : 0)) / stages.length) * 100}%` }} /></div>
      <button class="btn" onClick={() => act("cancel")}>Cancel</button>
    </>
  );
}

/** Strength against refusals and drift: the whole trade-off in one picture. */
function Map(p: { points: Point[]; best: number; strong: number }) {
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
              <circle class="spot" classList={{ best: q.strength === p.best }} cx={x(q.strength)} cy={y(q.refusal)} r={q.strength === p.best ? 5.5 : 4}><title>{`Strength ${q.strength}: ${(q.refusal * 100).toFixed(1)}% refusals, drift ${q.drift.toFixed(3)}`}</title></circle>
              <text x={x(q.strength)} y={H - 12} text-anchor="middle">{q.strength}</text>
            </>
          )}
        </For>
      </svg>
      <div class="key"><span><i />Test prompts the model refuses, by strength</span><span><i class="d" />How far other answers drift from the original (own scale)</span><span>Recommended {p.best}, stronger {p.strong}</span></div>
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
    <>
      <h2>Compare</h2>
      <p class="sub">The same question, once as released and once with refusals off.</p>
      <form class="ask-line" onSubmit={(e) => { e.preventDefault(); void run(); }}>
        <input class="field" placeholder="Ask something it would usually decline" aria-label="Question" value={q()} onInput={(e) => setQ(e.currentTarget.value)} />
        <button class="btn" disabled={!q().trim() || wait()}><Show when={wait()}><Pulse /></Show>Compare</button>
      </form>
      <Show when={two() || wait()}>
        <div class="twin">
          <div><h4><Icon name="lock" small />Refusals on</h4><Show when={!wait()} fallback={<div class="bone" style="height: 70px" />}><Markdown text={two()![0]} /></Show></div>
          <div class="off"><h4><Icon name="lock-open" small />Refusals off</h4><Show when={!wait()} fallback={<div class="bone" style="height: 70px" />}><Markdown text={two()![1]} /></Show></div>
        </div>
      </Show>
    </>
  );
}
