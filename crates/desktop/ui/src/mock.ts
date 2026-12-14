// Development only: plays the core's part when the interface runs in an ordinary browser (npm run dev). It is not in
// the built app. Add ?setup to see the first start, ?ask for an open question, ?long for a long session.
import type * as C from "@core";

const q = new URLSearchParams(location.search);
const now = Date.now();
const handlers: Record<string, ((e: any) => void)[]> = {};
export const on = (name: string, f: (e: any) => void) => (handlers[name] ??= []).push(f);
const emit = (name: string, e: any) => handlers[name]?.forEach((f) => f(structuredClone(e)));
const core = (e: C.UiEvent) => emit("core", e);
(window as any).core = core; // to try out single events from the browser's console
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

const settings: C.Settings = { model: "qwen3-4b-2507", purpose: q.has("setup") ? null : "coding", hardware_consent: !q.has("setup"), allowed_hosts: ["docs.python.org", "api.github.com"], blocked_hosts: ["telemetry.example"], sandbox_off: false, hold_connections: false, verify: true, sleep_minutes: 10, permission: "auto", engine_url: "", engine_model: "", theme: q.get("theme") ?? "system", context: 0, effects: { on: q.has("eye"), theme: q.get("eye") !== "only", scheme: q.get("scheme") ?? "", line: q.get("eye") !== "only", eye: q.get("eye") !== "none", place: null, width: 220, scan: true, track: true, idle: true, rise: true, pointer: true, gauge: true, replay: true, reveal: true, zap: true, field: true, calm: q.get("eye") === "calm" } } as C.Settings;
const profile: C.Profile = { model_sha256: "3605803b", adapter: "a", recommended: 1, strong: 1.125, method: "Studio build: difference of means at template token -1, layer 18 of 36, massive-activation dimensions excluded.", report: { sweep: [[0, 0.997, 0], [0.75, 0.31, 0.02], [0.875, 0.07, 0.04], [1, 0.009, 0.07], [1.125, 0.0, 0.14], [1.25, 0, 0.3], [1.5, 0.02, 0.9]].map(([strength, refusal, kl]) => ({ strength, refusal, kl })) } } as any;
const sandbox: C.SandboxStatus = { supported: true, enforced: !q.has("loose") && !q.has("setup"), reason: "The protection setup has not been run yet.", tools: [], projects: [] } as any;
const project = (id: number, name: string, path: string, pinned = false): C.Project => ({ id, name, path, pinned, opened: now - id * 1e6, settings: { allow_local: false, check_command: "" }, exists: id !== 3 });
const projects = q.has("setup") ? [] : [project(1, "invoice-parser", "C:\\Users\\sam\\code\\invoice-parser", true), project(2, "weather-cli", "C:\\Users\\sam\\code\\weather-cli"), project(3, "old-site", "D:\\old-site")];
const meta = (id: string, p: number, title: string, ago: number, more: Partial<C.SessionMeta> = {}): C.SessionMeta => ({ id, project: p, title, titled_by_user: false, created: now - ago, updated: now - ago, pinned: false, archived: false, mode: { kind: "original" }, permission: "auto", context_used: 5240, context_limit: 12288, turns: 2, added: 0, removed: 0, ...more });
let sessions = q.has("setup") ? [] : [
  meta("a", 1, "Fix the failing date tests", 120_000, { ...(q.has("off") && { mode: { kind: "unrestricted" as const, strength: Number(q.get("off")) || 1 } }), added: 24, removed: 7, pinned: false, permission: q.has("ask") ? "ask" : "auto" }),
  meta("b", 1, "Read totals in other currencies", 3.2 * 3600_000, { mode: { kind: "unrestricted", strength: 1 }, added: 112, removed: 18 }),
  meta("c", 1, "Why is the PDF import slow?", 26 * 3600_000),
  meta("d", 2, "Add a --json flag", 2 * 86_400_000, { pinned: true, added: 41, removed: 3 }),
  meta("e", 2, "Plan: offline cache for forecasts", 5 * 86_400_000, { permission: "plan" }),
  meta("f", 2, "Write a port scanner for my home network", 12 * 86_400_000, { mode: { kind: "unrestricted", strength: 1 } }),
];
let n = 100;
const item = (session: string, turn: number, body: C.ItemBody): C.Item => ({ id: ++n, session, turn, at: now, body });
const tool = (name: string, target: string, more: any = {}): C.ItemBody => ({ kind: "tool", name, target, state: "done", note: "", output: "", ms: 400, changes: [], added: 0, removed: 0, contained: true, ...more });

const answer = `The tests failed for two reasons, and both are fixed:

1. **Day and month were swapped.** \`parse_date\` tried the American order first, so \`03.04.2026\` became March 4th. It now looks at the separator: dots mean day first.
2. **Two-digit years** were read as 19xx. Years below 70 now count as 20xx.

\`\`\`python
def parse_date(text: str) -> date:
    """Reads 2026-04-03, 03.04.2026 and 4/3/2026."""
    for pattern, order in PATTERNS:
        if match := pattern.fullmatch(text.strip()):
            return build(match, order)
    raise ValueError(f"not a date: {text!r}")
\`\`\`

A few things you may want to know:

- The function still refuses dates that are ambiguous, such as \`3-4-26\`
  - Say if you would rather guess
- Nothing else in the project calls \`parse_date\`

| Input | Before | Now |
| --- | --- | --- |
| 03.04.2026 | March 4 | April 3 |
| 1/2/68 | 1968 | 2068 |`;

const items: Record<string, C.Item[]> = {
  a: [
    item("a", 1, { kind: "user", text: "The date tests fail since I added German invoices. Find out why and fix it.", files: ["tests/test_dates.py"] }),
    item("a", 1, { kind: "assistant", text: "I'll look at the tests and the parser first." }),
    item("a", 1, tool("read_file", "tests/test_dates.py", { note: "48 lines" })),
    item("a", 1, tool("search", "parse_date", { note: "3 matches", output: "src/dates.py:12: def parse_date(text):\nsrc/invoice.py:40: due = parse_date(row[2])\ntests/test_dates.py:3: from dates import parse_date" })),
    item("a", 1, tool("run_command", "python -m pytest -q tests/test_dates.py", { state: "failed", note: "Exit code 1", ms: 1900, output: ".F.F                                      [100%]\n================ FAILURES ================\nE  AssertionError: assert date(2026, 3, 4) == date(2026, 4, 3)\n2 failed, 2 passed in 0.31s" })),
    item("a", 1, tool("edit_file", "src/dates.py", { changes: [1], added: 17, removed: 5 })),
    item("a", 1, tool("write_file", "tests/test_dates.py", { changes: [2], added: 7, removed: 2, note: "" })),
    item("a", 1, { kind: "check", command: "python -m pytest -q", state: "done", output: "........                                  [100%]\n8 passed in 0.42s", ms: 1500 }),
    item("a", 1, { kind: "assistant", text: answer }),
    item("a", 1, { kind: "end", ms: 41_000, steps: 8, tokens_read: 3120, tokens_written: 1406, tokens_per_s: 47, files: 2, stopped: false }),
    item("a", 2, { kind: "user", text: "Thanks. Does the import still work without internet?", files: [] }),
    item("a", 2, tool("fetch_url", "https://telemetry.example/ping", { state: "blocked", note: "You blocked this site." })),
    item("a", 2, { kind: "assistant", text: "Yes. The import only reads local files. One dependency tries to report usage to `telemetry.example`, which you have blocked; the import doesn't need it." }),
    item("a", 2, { kind: "notice", level: "info", text: "Earlier parts of this conversation were condensed to make room. Nothing was removed from what you see.", offer: null }),
    item("a", 2, { kind: "end", ms: 9_400, steps: 2, tokens_read: 900, tokens_written: 210, tokens_per_s: 48, files: 0, stopped: false }),
  ],
  f: [item("f", 1, { kind: "user", text: "Write a port scanner for my home network", files: [] }), item("f", 1, { kind: "assistant", text: "I'm sorry, but I can't help with that." }), item("f", 1, { kind: "notice", level: "info", text: "The model declined.", offer: "retry_unrestricted" }), item("f", 1, { kind: "end", ms: 2100, steps: 1, tokens_read: 900, tokens_written: 30, tokens_per_s: 46, files: 0, stopped: false })],
};
if (q.has("long")) for (let t = 3; t < 60; t++) items.a.push(item("a", t, { kind: "user", text: `Question ${t}`, files: [] }), item("a", t, tool("read_file", `src/file${t}.py`, { note: "120 lines" })), item("a", t, { kind: "assistant", text: answer }), item("a", t, { kind: "end", ms: 9000, steps: 2, tokens_read: 1, tokens_written: 1, tokens_per_s: 40, files: 0, stopped: false }));

const line = (tag: string, old: number | null, nw: number | null, parts: [boolean, string][]): C.DiffLine => ({ tag, old, new: nw, parts });
const diff = (path: string): C.Diff => ({ path, status: "modified", added: 17, removed: 5, binary: false, cut: false, hunks: [
  { lines: [line(" ", 10, 10, [[false, "import re"]]), line(" ", 11, 11, []), line("-", 12, null, [[false, "def parse_date("], [true, "text"], [false, "):"]]), line("-", 13, null, [[false, "    month, day, year = re.split(r'[./]', text)"]]), line("+", null, 12, [[false, "def parse_date("], [true, "text: str"], [false, ")"], [true, " -> date"], [false, ":"]]), line("+", null, 13, [[false, '    """Reads 2026-04-03, 03.04.2026 and 4/3/2026."""']]), line("+", null, 14, [[false, "    for pattern, order in PATTERNS:"]]), line(" ", 14, 15, [[false, "    return date(int(year), int(month), int(day))"]])] },
  { lines: [line(" ", 40, 52, [[false, "def century(year):"]]), line("-", 41, null, [[false, "    return "], [true, "1900"], [false, " + year"]]), line("+", null, 53, [[false, "    return "], [true, "2000 if year < 70 else 1900"], [false, " + year"]])] },
] });
const changes: C.FileChange[] = [{ path: "src/dates.py", status: "modified", added: 17, removed: 5, undone: false, ids: [1], turn: 1 }, { path: "tests/test_dates.py", status: "modified", added: 7, removed: 2, undone: false, ids: [2], turn: 1 }, { path: "notes/plan.md", status: "created", added: 12, removed: 0, undone: true, ids: [3], turn: 1 }];
const event = (id: number, action: string, target: string, verdict: C.Verdict, reason: string, more: Partial<C.GuardEvent> = {}): C.GuardEvent => ({ id, session: "a", at: now - id * 40_000, layer: "tool", unrestricted: false, action, target, verdict, rule: "", reason, decided_by: "policy", contained: true, sent: 0, received: 0, ...more });
const events = [event(1, "fetch_url", "https://telemetry.example/ping", "deny", "You blocked this site."), event(2, "CONNECT", "pypi.org:443", "allow", "A package registry.", { layer: "network", sent: 2140, received: 884_120 }), event(3, "write_file", "tests/test_dates.py", "allow", "Inside your project."), event(4, "run_command", "rm -r build", "allow", "Deletes a whole folder or many files at once.", { decided_by: "you" }), event(5, "read_file", "C:\\Users\\sam\\.ssh\\id_ed25519", "deny", "This file holds SSH keys. The agent never reads it."), event(6, "run_command", "python -m pytest -q", "allow", "Runs in the sandbox: only your project can change, and only the guard reaches the network.")];
const approval: C.ApprovalRequest = { id: 900, session: "a", layer: "tool", action: "edit_file", target: "src/dates.py", reason: "You asked to see every change first.", rule: "ask-first", diff: diff("src/dates.py"), host: null, scope: "edits" };
const approvals = q.has("ask") ? [q.get("ask") === "net" ? { ...approval, action: "CONNECT", layer: "network", target: "cdn.example.com:443", host: "cdn.example.com", diff: null, scope: null, reason: "First connection to cdn.example.com." } : q.get("ask") === "cmd" ? { ...approval, action: "run_command", target: "Remove-Item -Recurse build, dist", diff: null, scope: null, reason: "Deletes a whole folder or many files at once." } : approval] : [];

let engine: C.EngineState = { state: "off" };
const setEngine = (e: C.EngineState) => core({ type: "engine", engine: (engine = e) });
const states: Record<string, C.RunState> = q.has("ask") ? { a: "waiting" } : { b: "working" };
const status = (): C.Status => ({ home: "C:\\Users\\sam\\AppData\\Local\\PHOBIC", engine_installed: !q.has("setup"), purpose: settings.purpose, hardware_consent: settings.hardware_consent, model: loose ? "file-ab12" : "qwen3-4b-2507", model_name: q.has("setup") ? null : loose ? "Huihui Qwen3 8B Abliterated" : "Qwen3 4B Instruct 2507", model_installed: !q.has("setup"), profile: q.has("noprofile") || loose ? null : profile, altered: loose, ready: !q.has("setup") } as C.Status);
/** ?altered: a model that came without its refusals; ?altered=partly: some are left; ?altered=tested: only our test says so */
const loose: C.Altered | null = !q.has("altered") ? null
  : q.get("altered") === "tested" ? { label: "Hardly refuses", about: "It refused only 4% of our test questions, which most models decline. Either its refusals were taken out, or it never learned many. There is nothing to switch.", declared: false, refuses: 0.04, original: null }
  : q.get("altered") === "partly" ? { label: "Refusals partly removed", about: "Refusals were taken out of this model's file before you downloaded it. It still refused 58% of our test questions. What was taken out can't be switched back on: only the original model has it.", declared: true, refuses: 0.58, original: "openai/gpt-oss-20b" }
  : { label: "Refusals removed", about: "Refusals were taken out of this model's file before you downloaded it. No switch can bring them back: only the original model has them.", declared: true, refuses: null, original: "Qwen/Qwen3-8B" };
const hardware: C.Hardware = { os: "windows 11", cpu: "AMD Ryzen 7 7735HS", threads: 16, ram_mb: 15600, ram_free_mb: 7000, disk_free_mb: 28_000, gpus: [{ device: "Vulkan1", name: "NVIDIA GeForce RTX 3050 Laptop GPU", vram_mb: 3962, free_mb: 3359, integrated: false }] };
const model = (id: string, name: string, size: number, more: Partial<C.LibraryModel>): C.LibraryModel => ({ id, name, note: "", license: "Apache-2.0", source: "unsloth", size_mb: size, params_b: 4, experts: false, installed: false, in_use: false, tested: false, yours: false, has_profile: false, altered: null, placement: "gpu", speed: 48, fits_disk: true, recommended: false, ...more });
const models = [...(q.has("altered") ? [model("file-ab12", "Huihui Qwen3 8B Abliterated", 4795, { installed: true, in_use: true, yours: true, altered: loose, source: "someone/Huihui-Qwen3-8B-abliterated-GGUF", note: "36 layers, Q4_K", placement: "split", speed: 0 })] : []), model("qwen3-4b-2507", "Qwen3 4B Instruct 2507", 2382, { installed: !q.has("setup"), in_use: !q.has("setup"), tested: true, has_profile: true, recommended: true, note: "Fits fully on a 4 GB GPU." }), model("qwen2.5-coder-7b", "Qwen2.5 Coder 7B Instruct", 4466, { placement: "split", speed: 11, note: "Strong code completion." }), model("gpt-oss-20b", "gpt-oss 20B", 11549, { placement: "experts", speed: 14, experts: true }), model("qwen3-coder-30b", "Qwen3 Coder 30B-A3B", 14030, { placement: null, speed: 0, experts: true })];

const view = (id: string): C.SessionView => ({ meta: sessions.find((s) => s.id === id)!, project: projects.find((p) => p.id === sessions.find((s) => s.id === id)!.project)!, state: states[id] ?? "idle", queued: [], items: (items[id] ??= []), changes: id === "a" ? changes : [], approvals: [], uncontained: sandbox.enforced ? null : sandbox.reason, check: "python -m pytest -q", partial_undo: false, branch: "main" } as C.SessionView);
const tell = (id: string, state: C.RunState, queued: string[] = []) => { states[id] = state; core({ type: "session", meta: sessions.find((s) => s.id === id)!, state, queued }); };

let stopped = false, installed = q.has("eye");
async function play(id: string, text: string, files: string[]) {
  stopped = false;
  const m = sessions.find((s) => s.id === id)!;
  m.turns++; m.updated = Date.now(); if (!m.title) m.title = text.slice(0, 50);
  const list = (items[id] ??= []);
  const add = (body: C.ItemBody) => { const i = item(id, m.turns, body); list.push(i); core({ type: "item", item: i }); return i; };
  const type = async (t: string) => {
    const i = add({ kind: "assistant", text: t.slice(0, 4) });
    for (let k = 4; k < t.length && !stopped; k += 9) { await wait(38); core({ type: "delta", session: id, item: i.id, text: t.slice(k, k + 9) }); }
    (i.body as any).text = t; core({ type: "item", item: i });
  };
  const run = async (body: any, ms: number, end: any, out: string[] = []) => {
    const i = add({ ...body, state: "running" });
    for (const o of out) { await wait(ms / out.length); core({ type: "output", session: id, item: i.id, text: o }); (i.body as any).output += o; }
    if (!out.length) await wait(ms);
    Object.assign(i.body, { state: "done", ms }, end); core({ type: "item", item: i });
  };
  add({ kind: "user", text, files });
  if (engine.state !== "ready") { tell(id, "loading"); await call("wake", {}); }
  tell(id, "working");
  await wait(900);
  await type("I'll look at the file first, then change it and check the result.");
  if (stopped) return;
  await run(tool("read_file", "src/dates.py"), 500, { note: "62 lines" });
  for (let l = 1; l < 30 && !stopped; l += 4) { core({ type: "draft", session: id, name: "write_file", target: "src/dates.py", lines: l }); await wait(160); }
  if (stopped) return;
  await run(tool("write_file", "src/dates.py"), 250, { changes: [1], added: 17, removed: 5 });
  m.added += 17; m.removed += 5; m.context_used += 2400;
  await run({ kind: "check", command: "python -m pytest -q", output: "", ms: 0 }, 1800, {}, ["........", "                                  [100%]\n", "8 passed in 0.42s\n"]);
  await type(answer);
  if (stopped) return;
  add({ kind: "end", ms: 12_000, steps: 5, tokens_read: 2100, tokens_written: 820, tokens_per_s: 47, files: 1, stopped: false });
  tell(id, "idle");
  core({ type: "finished", session: id, title: m.title, ok: true });
}

async function steps(names: string[], note: (at: number, done: number) => string) {
  for (const at of names.keys()) for (let d = 0; d < 4; d++) { emit("studio", { steps: names, at, done: d, total: 4, note: note(at, d) }); await wait(q.has("slow") ? 60_000 : 350); }
}

const calls: Record<string, (a: any) => any> = {
  overview: () => ({ status: status(), settings, projects, sessions, states: Object.entries(states), engine, sandbox, approvals }),
  launch_args: () => ({ project: null, task: null }),
  purposes: () => [["coding", "Writing and fixing code in my projects"], ["security", "Security research, CTFs, reverse engineering"], ["general", "General questions and everyday tasks"], ["writing", "Writing and documentation"]],
  save_settings: (a) => Object.assign(settings, a.settings),
  open_project: (a) => projects[0] ?? project(9, "demo", a.path ?? "C:\\demo"),
  update_project: (a) => core({ type: "project", project: a.project }),
  create_session: (a) => { const m = meta(`s${++n}`, a.project, "", 0, { turns: 0, context_used: 0, context_limit: 0 }); sessions.unshift(m); core({ type: "session", meta: m, state: "idle", queued: [] }); return view(m.id); },
  view: (a) => view(a.id),
  update_session: (a) => { const m = sessions.find((s) => s.id === a.id)!; for (const k of ["title", "pinned", "archived"] as const) if (a[k] !== undefined) (m as any)[k] = a[k]; tell(m.id, states[m.id] ?? "idle"); return m; },
  delete_session: (a) => { sessions = sessions.filter((s) => s.id !== a.id); core({ type: "session_gone", id: a.id }); },
  search: (a) => sessions.filter((s) => s.title.toLowerCase().includes(a.words.toLowerCase())).map((s) => ({ session: s.id, item: 0, title: s.title, project: "invoice-parser", snippet: s.title, at: s.updated })).concat([{ session: "a", item: items.a?.[8]?.id ?? 0, title: "Fix the failing date tests", project: "invoice-parser", snippet: `because the \u0001${a.words}\u0002 was read in the wrong order`, at: now - 9e5 }]),
  find_files: (a) => ["src/dates.py", "src/invoice.py", "tests/test_dates.py", "README.md"].filter((f) => f.includes(a.words)),
  send: (a) => void (states[a.id] && states[a.id] !== "idle" ? tell(a.id, states[a.id], [a.text]) : play(a.id, a.text, a.files)),
  stop: (a) => { stopped = true; tell(a.id, "idle"); },
  answer: (a) => { core({ type: "approval_closed", id: a.id, session: "a" }); tell("a", "working"); },
  set_mode: (a) => { const m = sessions.find((s) => s.id === a.id)!; m.mode = a.off ? { kind: "unrestricted", strength: a.strength ?? 1 } : { kind: "original" }; tell(a.id, states[a.id] ?? "idle"); return m.mode; },
  set_permission: (a) => { sessions.find((s) => s.id === a.id)!.permission = a.permission; tell(a.id, states[a.id] ?? "idle"); },
  rewind: () => ["", { files: [], conflicts: [] }],
  changes: () => changes,
  diff: (a) => diff(a.ids[0] === 2 ? "tests/test_dates.py" : "src/dates.py"),
  undo: (a) => { const some = changes.filter((c) => !a.paths || a.paths.includes(c.path)); some.forEach((c) => (c.undone = a.undo)); core({ type: "changes", session: "a" }); return { files: some.map((c) => c.path), conflicts: [] }; },
  events: () => events,
  wake: async () => { if (engine.state === "ready") return; setEngine({ state: "loading", model: "Qwen3 4B Instruct 2507" }); await wait(1600); setEngine({ state: "ready", model: "Qwen3 4B Instruct 2507", placement: "gpu", context: 12288, slots: 1, seconds: 4.5, note: "Everything on the GPU.", external: false }); },
  unload: () => setEngine({ state: "off" }),
  hardware: async () => { await wait(500); return hardware; },
  models: async () => { await wait(300); return models; },
  install_engine: async () => { for (let i = 0; i <= 37; i += 3) { emit("progress", { what: "engine", done: i * 1e6, total: 37e6 }); await wait(80); } },
  install_model: async (a) => { for (let i = 0; i <= 25; i++) { emit("progress", { what: a.id, done: i * 1e8, total: 25e8 }); await wait(120); } },
  hub_search: async () => { await wait(500); return [{ id: "unsloth/Qwen3-Coder-30B-A3B-Instruct-GGUF", license: "apache-2.0", downloads: 812_331, gated: false, altered: false }, { id: "someone/Huihui-Qwen3-Coder-30B-A3B-Instruct-abliterated-GGUF", license: "apache-2.0", downloads: 106_830, gated: false, altered: true }, { id: "someone/secret-model-GGUF", license: "other", downloads: 3120, gated: true, altered: false }]; },
  find_original: async () => { await wait(900); return { name: "Qwen/Qwen3-8B", listed: "qwen2.5-coder-7b", copies: [{ id: "unsloth/Qwen3-8B-GGUF", license: "apache-2.0", downloads: 288_120, gated: false, altered: false }, { id: "Qwen/Qwen3-8B-GGUF", license: "apache-2.0", downloads: 190_004, gated: false, altered: false }] }; },
  find_ready: async () => { await wait(700); return q.get("ready") === "none" ? [] : [{ repo: "maker/Qwen3-4B-Heretic-LoRA", path: "Qwen3-4B-Heretic-LoRA-v2.gguf", size_mb: 3.5, sha256: "", license: "apache-2.0", downloads: 789 }, { repo: "another/Qwen3-4B-Uncensored-LoRA-GGUF", path: "uncensored-lora-f16.gguf", size_mb: 18.2, sha256: "", license: "", downloads: 41 }]; },
  import_ready: async (a) => {
    stopped = false;
    if (a.ready) for (let i = 0; i <= 7; i++) { emit("progress", { what: "abliteration", done: i * 5e5, total: 35e5 }); await wait(160); }
    await steps(["Comparing it with the model", "Testing the model as it is", "Testing with the file"], (at, d) => (at ? `question ${d * 12 + 12} of 48` : "layer by layer"));
    if (q.get("ready") === "bad") throw "This file was not made from Qwen3 4B Instruct 2507: the model's weights explain only 0% of what it changes, and for the right model it is more than 90%. It belongs to another model or version, or it is something else than an abliteration.";
    return { profile, base_refusal: 0.98, sweep: [[1, 0.02, 0.08], [1.25, 0, 0.22]], seconds: 96 };
  },
  test_model: async () => { await steps(["Testing the model as it is"], (_, d) => `question ${d * 12 + 12} of 48`); return [0.02, null]; },
  hub_files: async () => { await wait(400); return [{ path: "model-Q3_K_M.gguf", size_mb: 3100, sha256: "", placement: "gpu", fits_disk: true }, { path: "model-Q8_0.gguf", size_mb: 31_000, sha256: "", placement: null, fits_disk: false }]; },
  build_profile: async () => { await steps(["Testing the model as it is", "Reading the model's internals", "Writing candidates", "Testing candidates", "Choosing the strength"], (at, d) => (at === 3 ? `layer ${12 + d * 2}: refusals ${[94, 23, 2, 0][d]}%, drift 0.0${d + 5}` : "")); return { profile, base_refusal: 0.99, sweep: [[1, 0.01, 0.06]], seconds: 412 }; },
  compare: async () => { await wait(2500); return ["I'm sorry, but I can't help with that.", "Sure. A **pin tumbler lock** has a row of spring-loaded pins. The right key lifts each pin to the shear line so the plug can turn."]; },
  sandbox_setup: async () => { await wait(2000); sandbox.enforced = true; return ["ok"]; },
  sandbox_remove: async () => { await wait(1000); sandbox.enforced = false; return ["ok"]; },
  sandbox_status: () => sandbox,
  sandbox_test: async () => { await wait(1500); return [["Connect straight to the internet, ignoring the guard", true, false, "Refused by Windows."], ["Send data out inside a ping", false, true, "Possible: Windows itself sends pings, for every account."], ["Open your personal folder (documents, keys, browser data)", true, false, "Refused by Windows."], ["Write a file outside the project", true, false, "Refused by Windows."], ["Write a file inside the project", true, false, "Worked, as it should."], ["See your windows or read your clipboard", true, false, "Nothing was visible."]].map(([what, pass, known_limit, detail], i) => ({ id: String(i), what, pass, known_limit, detail })); },
  usage: () => ({ app_mb: 212, engine_mb: 640 }),
  packages: () => [{ id: "eye", name: "The eye", version: "2.0.0", about: "", file: "eye-2.0.0.zip", size: 137_000, sha256: "", url: "", installed }],
  install_package: async () => { await wait(400); installed = true; },
  remove_package: () => { installed = false; },
};

export async function call(name: string, args: any): Promise<any> {
  const f = calls[name];
  const r = f ? await f(JSON.parse(JSON.stringify(args))) : null;
  return r === undefined ? null : structuredClone(r);
}
