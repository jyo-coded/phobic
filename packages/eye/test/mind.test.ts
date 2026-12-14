// node --test packages/eye/test/   (Node runs TypeScript itself)
import assert from "node:assert/strict";
import { test } from "node:test";
import { of, ramp } from "../src/colours.ts";
import { Mind, moods, type Look, type MoodName } from "../src/mind.ts";

const session = (state: string) => ({ type: "session", meta: { id: "s", mode: { kind: "original" } }, state, queued: [] }) as any;
const stance = (stance: string) => ({ type: "stance", stance }) as any;
const item = (body: object) => ({ type: "item", item: { id: 1, session: "s", turn: 1, at: 0, body } }) as any;
const tool = (name: string, state: string) => item({ kind: "tool", name, target: "a.py", state, note: "", output: "", ms: 0, changes: [], added: 0, removed: 0 });
const view = (more = {}) => ({ type: "view", run: "idle", stance: "on", asked: false, empty: false, ...more }) as any;
const guard = (layer: string, verdict: string) => ({ type: "guard", event: { layer, verdict } }) as any;

/** An eye with a clock that only moves when told to. */
function lab(seed = 0.5) {
  const mind = new Mind(() => seed);
  let now = 1000;
  const aim = (l: Look) => (l === "tail" ? ([-0.5, 0.5] as const) : null);
  const run = (ms: number) => {
    const seen: MoodName[] = [];
    let wait = 0;
    for (const end = now + ms; now < end; now += 16) { wait = mind.tick(now, 16, aim); if (seen.at(-1) !== mind.mood) seen.push(mind.mood); }
    return { seen, wait };
  };
  return { mind, run, hear: (e: any) => mind.hear(e, now), feel: (f: any) => mind.feel(f, now) };
}

test("a whole turn follows the agent, step by step", () => {
  const { mind, run, hear } = lab();
  const on = (e: any) => { hear(e); run(40); return mind.mood; };
  assert.equal(on(item({ kind: "user", text: "fix it", files: [] })), "idle", "it looks up, but nothing runs yet, so it doesn't pretend");
  assert.equal(on(session("loading")), "scan");
  mind.scanned();
  assert.equal(on(session("loading")), "loading");
  assert.equal(on(session("working")), "thinking");
  assert.equal(on(item({ kind: "assistant", text: "I'll" })), "writing");
  assert.equal(on({ type: "draft", session: "s", name: "write_file", target: "a.py", lines: 4 }), "drafting");
  for (const [name, mood] of [["read_file", "reading"], ["search", "reading"], ["write_file", "editing"], ["run_command", "running"], ["fetch_url", "reaching"], ["something_new", "running"]]) {
    assert.equal(on(tool(name, "running")), mood);
    assert.equal(on(tool(name, "done")), "thinking");
  }
  assert.equal(on(item({ kind: "check", command: "t", state: "running", output: "", ms: 0 })), "checking");
  assert.equal(on(item({ kind: "check", command: "t", state: "done", output: "", ms: 0 })), "passed");
  assert.equal(on(item({ kind: "end", ms: 1, stopped: false })), "done");
  hear(session("idle"));
  assert.deepEqual(run(3000).seen, ["done", "idle"]);
});

test("it never looks busy when the agent is not", () => {
  const { mind, run, hear, feel } = lab();
  const busy = new Set<MoodName>(["scan", "queued", "loading", "thinking", "writing", "drafting", "reading", "editing", "running", "reaching", "checking", "ask"]);
  hear(view());
  for (const e of [tool("run_command", "running"), item({ kind: "assistant", text: "x" }), { type: "draft", session: "s", name: "x", target: "", lines: 1 }, { type: "delta", session: "s", item: 1, text: "x" }]) {
    hear(e); // left over from a turn that was stopped
    assert.ok(!run(400).seen.some((m) => busy.has(m)));
  }
  feel("type"); feel("poke"); feel("return");
  assert.ok(!run(400_000).seen.some((m) => busy.has(m)));
});

test("a question waits openly, whatever else happens, until it is answered", () => {
  const { mind, run, hear } = lab();
  hear(session("working")); hear(guard("tool", "deny")); hear(tool("edit_file", "failed"));
  run(40);
  hear({ type: "approval", request: { id: 7 } }); hear(session("waiting"));
  assert.deepEqual(run(120_000).seen, ["ask"]);
  assert.equal(mind.tone, "need");
  hear({ type: "approval_closed", id: 7, session: "s" }); hear(session("working"));
  run(40);
  assert.equal(mind.mood, "thinking");
});

test("refused, failed and connected each get their own short answer", () => {
  const { run, hear } = lab();
  hear(session("working")); hear(tool("run_command", "running")); run(100);
  hear(guard("network", "allow"));
  assert.deepEqual(run(1500).seen, ["link", "running"]);
  hear(guard("network", "deny"));
  assert.deepEqual(run(2500).seen, ["flinch", "refused", "running"]);
  hear(guard("tool", "allow"));
  assert.deepEqual(run(500).seen, ["running"], "an allowed step is nothing special");
  hear(tool("run_command", "failed"));
  assert.deepEqual(run(2500).seen, ["failed", "thinking"]);
});

test("longer work outside of a conversation, with its real progress", () => {
  const { mind, run, hear } = lab();
  const job = (job: string, state: string, part = 0) => ({ type: "job", job, state, part, text: "" }) as any;
  hear(view()); run(2000);
  for (const [name, mood] of [["build_profile", "operating"], ["install_model", "fetching"], ["sandbox_test", "probing"]] as const) {
    hear(job(name, "running")); run(900);
    assert.equal(mind.mood, mood);
    const before = { ...mind.pose };
    hear(job(name, "running", 0.9)); run(900);
    if (name === "build_profile") assert.ok(mind.tone === "flare" && mind.pose.tint > before.tint + 0.4, "the colour comes as far as the work is done");
    if (name === "install_model") assert.ok(mind.pose.pupil > before.pupil + 0.4);
    hear(job(name, "ok"));
    assert.deepEqual(run(2500).seen, ["ready", "idle"]);
  }
  hear(job("install_model", "running")); run(200); hear(job("install_model", "cancelled"));
  assert.deepEqual(run(2500).seen, ["stopped", "idle"]);
});

test("you come close, and you ask it to read along", () => {
  const { mind, run, hear, feel } = lab();
  hear(view()); run(3000);
  const wide = mind.pose.pupil;
  feel("near"); run(500);
  assert.ok(mind.mood === "idle" && mind.look === "pointer" && mind.pose.pupil > wide + 0.2);
  // reading with you starts at once and goes on, whatever you do meanwhile
  run(3000); mind.along = true; feel("poke");
  assert.deepEqual(run(300).seen, ["along"]);
  for (const f of ["scroll", "select", "move", "near", "poke"]) feel(f);
  assert.deepEqual(run(9000).seen, ["along"]);
  assert.equal(mind.look, "words");
  hear(session("working")); run(40);
  assert.equal(mind.mood, "thinking", "work comes first");
  hear(session("idle")); mind.along = false;
  assert.equal((run(40), mind.mood), "idle");
});

test("where the line to your pointer goes, the iris looks", () => {
  const { mind, run, hear, feel } = lab();
  hear(view()); run(3000);
  mind.led = true; feel("move"); run(60);
  assert.equal(mind.look, "pointer");
  run(2800);
  assert.equal(mind.look, "pointer", "a short rest is not a rest");
  // it rests for three seconds: now the eye looks straight at you, and doesn't look around meanwhile
  run(400);
  for (let s = 0; s < 60; s++) { run(1000); assert.ok(mind.look === "you" && Math.hypot(mind.pose.x, mind.pose.y) < 0.02, `looks at ${mind.look} after ${s} s`); }
  // the first movement, and it follows again
  feel("move"); run(40);
  assert.equal(mind.look, "pointer");
  // while the agent works your pointer comes first as long as it moves; then it goes back to the work
  hear(session("working")); hear(item({ kind: "assistant", text: "x" })); run(1300);
  assert.equal(mind.look, "tail");
  for (let i = 0; i < 20; i++) { feel("move"); run(100); assert.ok(mind.mood === "writing" && mind.look === "pointer"); }
  run(1300);
  assert.equal(mind.look, "tail");
  // only reading with you is not interrupted
  hear(session("idle")); mind.along = true; feel("move"); run(200);
  assert.ok(mind.mood === "along" && mind.look === "words");
  mind.along = false; mind.led = false; run(200);
  assert.notEqual((run(3000), mind.look), "words");
});

test("the colour is that of the refusal switch, and every switching shows once", () => {
  const { mind, run, hear } = lab(), shown = () => [mind.pose.green, mind.pose.grey, mind.pose.tint].map((v) => Math.round(v * 100));
  run(3000);
  assert.deepEqual(shown(), [0, 100, 0], "nothing is known yet: grey");
  hear(stance("on"));
  assert.ok(!run(3000).seen.includes("locked"), "it only became known");
  assert.deepEqual(shown(), [100, 0, 0], "refusals on: green");
  hear(stance("off"));
  assert.deepEqual(run(4000).seen, ["unlocked", "idle"]);
  assert.deepEqual(shown(), [0, 0, 0], "off: the amber it always had");
  hear(stance("stronger"));
  assert.deepEqual(run(4000).seen, ["unlocked", "idle"]);
  assert.deepEqual(shown(), [0, 0, 85], "stronger: burning red");
  assert.equal(mind.tone, "flare");
  hear(stance("on"));
  const way: number[] = [];
  for (let i = 0; i < 40; i++) { run(16); way.push(mind.pose.green); }
  assert.ok(way.every((v, i) => !i || v >= way[i - 1]) && way[2] < 0.3 && way[39] > 0.85, "it goes over smoothly");
  run(4000);
  assert.deepEqual(shown(), [100, 0, 0]);
  hear(view({ stance: "unknown" })); run(3000);
  assert.deepEqual(shown(), [0, 100, 0]);
  // a session that wants refusals off says nothing about what really happens
  hear(stance("on")); hear({ ...session("idle"), meta: { mode: { kind: "unrestricted", strength: 1 } } }); run(3000);
  assert.deepEqual(shown(), [100, 0, 0]);
});

test("green looks green and each state can be told from the others, on dark and on paper", () => {
  for (const dark of [true, false]) {
    const green = ramp("green", dark);
    for (let i = 24; i < 56; i++) assert.ok(green[i * 3 + 1] > green[i * 3] && green[i * 3 + 1] > green[i * 3 + 2], `step ${i}`);
    assert.ok(green[0] > green[1], "hazel at the pupil");
    const look = (s: "on" | "off" | "stronger" | "unknown") => { const c = of(s, dark), r = ramp(c.iris, dark); return [0, 1, 2].map((k) => r[30 * 3 + k] + (c.flare[k] - r[30 * 3 + k]) * c.heat * 0.86); };
    const all = (["on", "off", "stronger", "unknown"] as const).map(look);
    for (const [i, a] of all.entries()) for (const b of all.slice(i + 1)) assert.ok(Math.hypot(...a.map((v, k) => v - b[k])) > (dark ? 30 : 18), `${a} and ${b}`);
  }
});

test("it rests, gets tired and sleeps; then it costs nothing until you do something", () => {
  const { mind, run, hear, feel } = lab();
  hear(view()); run(1500);
  assert.deepEqual(run(300_000).seen, ["idle", "drowsy", "asleep"]);
  assert.equal(mind.pose.lid, 0);
  assert.equal(run(16).wait, Infinity);
  for (const f of ["move", "type", "poke", "scroll"]) {
    feel(f); run(900);
    assert.ok(mind.pose.lid > 0.3, `${f} wakes it`);
    run(200_000);
    assert.equal(mind.mood, "asleep");
  }
});

test("while you scroll or select it narrows and stays", () => {
  const { mind, run, hear, feel } = lab();
  hear(view()); run(3000);
  for (let i = 0; i < 40; i++) { feel("scroll"); run(300); }
  assert.ok(mind.mood === "quiet" && mind.pose.here === 1 && mind.pose.lid < moods.idle.lid && mind.pose.lid > 0.3);
  assert.deepEqual(run(9000).seen, ["quiet", "idle"]);
});

test("at rest it blinks and is still otherwise", () => {
  const { mind, run, hear } = lab();
  hear(view()); run(3000);
  let frames = 0, blinks = 0, shut = false, now = 10_000;
  for (const end = now + 30_000; now < end; ) {
    const wait = mind.tick(now, 16, () => null);
    frames++;
    if (mind.pose.lid < 0.15 && !shut) blinks++;
    shut = mind.pose.lid < 0.15;
    now += wait || 16;
  }
  assert.ok(blinks >= 3 && blinks <= 12, `${blinks} blinks in 30 s`);
  assert.ok(frames < 400, `${frames} pictures in 30 s`); // a steady 60 a second would be 1800
});

test("low motion: poses change at once and nothing else moves", () => {
  const { mind, hear } = lab();
  mind.still = true;
  hear(view({ run: "working" })); hear(item({ kind: "assistant", text: "x" }));
  mind.tick(1000, 16, () => [1, 1]);
  const pose = { ...mind.pose };
  assert.ok(pose.lid === moods.writing.lid && pose.here === 1 && pose.x < 0, "it looks towards the text, not at every word");
  for (let t = 1016; t < 9000; t += 16) assert.ok(mind.tick(t, 16, () => [Math.sin(t), 0]) > 0);
  assert.deepEqual(mind.pose, pose);
});

test("without the idle life it stays open and does not blink", () => {
  const { mind, run, hear } = lab();
  mind.lively = false;
  hear(view()); run(2000);
  const { seen, wait } = run(200_000);
  assert.deepEqual(seen, ["idle"]);
  assert.ok(wait > 0 && mind.pose.lid === moods.idle.lid);
});
