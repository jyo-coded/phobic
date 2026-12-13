// The typed bridge to the Rust core. In a plain browser (development) it falls back to a small simulation.
import type * as C from "@core";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export const inApp = !import.meta.env.DEV && "__TAURI_INTERNALS__" in window;

export type Probe = { id: string; what: string; pass: boolean; known_limit: boolean; detail: string };
export type Progress = { what: string; done: number; total: number | null };
/** `steps` are all of them, `at` is the one it is doing */
export type StudioProgress = { steps: string[]; at: number; done: number; total: number; note: string };
export type StudioOutcome = { profile: C.Profile; base_refusal: number; sweep: [number, number, number][]; seconds: number };

/** name → [arguments, result] */
type Calls = {
  overview: [{}, C.Overview];
  launch_args: [{}, Launch];
  ready: [{}, void];
  purposes: [{}, [string, string][]];
  save_settings: [{ settings: C.Settings }, void];
  reveal: [{ project: number; path: string }, void];
  open_link: [{ url: string }, void];
  open_project: [{ path: string | null }, C.Project | null];
  update_project: [{ project: C.Project }, void];
  remove_project: [{ id: number }, void];
  create_session: [{ project: number }, C.SessionView];
  view: [{ id: string }, C.SessionView];
  update_session: [{ id: string; title?: string; pinned?: boolean; archived?: boolean }, C.SessionMeta];
  delete_session: [{ id: string }, void];
  search: [{ words: string }, C.Hit[]];
  find_files: [{ project: number; words: string }, string[]];
  send: [{ id: string; text: string; files: string[] }, void];
  stop: [{ id: string }, void];
  answer: [{ id: number; answer: C.Answer }, void];
  set_mode: [{ id: string; off: boolean; strength: number | null }, C.Mode];
  set_permission: [{ id: string; permission: C.Permission }, void];
  condense: [{ id: string }, void];
  rewind: [{ id: string; turn: number; files: boolean; force: boolean }, [string, C.UndoResult]];
  changes: [{ id: string }, C.FileChange[]];
  diff: [{ id: string; ids: number[] }, C.Diff];
  undo: [{ id: string; paths: string[] | null; undo: boolean; force: boolean }, C.UndoResult];
  events: [{ id: string | null; before: number | null }, C.GuardEvent[]];
  wake: [{}, void];
  unload: [{}, void];
  hardware: [{ fresh: boolean }, C.Hardware];
  models: [{}, C.LibraryModel[]];
  choose_model: [{ id: string }, void];
  install_engine: [{}, void];
  install_model: [{ id: string }, void];
  remove_model: [{ id: string }, void];
  add_model_file: [{}, string | null];
  hub_search: [{ words: string }, C.HubRepo[]];
  hub_files: [{ repo: string }, C.HubFile[]];
  hub_install: [{ repo: string; file: C.HubFile; license: string }, string];
  find_original: [{ id: string }, C.Original];
  cancel: [{}, void];
  build_profile: [{}, StudioOutcome];
  /** Share of the test questions it refuses: asked to answer at once, and thinking first */
  test_model: [{}, [number, number | null]];
  find_ready: [{}, C.Ready[]];
  /** Without one, you are asked for a file. null: you chose none */
  import_ready: [{ ready: C.Ready | null }, StudioOutcome | null];
  remove_profile: [{}, void];
  compare: [{ question: string; strength: number | null }, [string, string]];
  sandbox_setup: [{}, string[]];
  sandbox_remove: [{}, string[]];
  sandbox_status: [{}, C.SandboxStatus];
  sandbox_test: [{}, Probe[]];
  usage: [{}, { app_mb: number; engine_mb: number }];
  packages: [{}, C.Package[]];
  install_package: [{ id: string }, void];
  remove_package: [{ id: string }, void];
};

export type Launch = { project: string | null; task: string | null };
type Events = { launch: Launch; core: C.UiEvent; progress: Progress; studio: StudioProgress; "maximize-hover": boolean };

export type CallName = keyof Calls;
export type CallArgs<K extends CallName> = Calls[K][0];
export type CallResult<K extends CallName> = Calls[K][1];

const simulated = import.meta.env.DEV && !inApp ? import("./mock") : null;

/** Work that takes a while. Optional extras are told when it begins and how it ends. */
export type Job = "build_profile" | "import_ready" | "test_model" | "compare" | "install_engine" | "install_model" | "hub_install" | "sandbox_test";
const jobs = new Set<string>(["build_profile", "import_ready", "test_model", "compare", "install_engine", "install_model", "hub_install", "sandbox_test"] satisfies Job[]);
export const jobWatch: { tell?: (job: Job, state: "running" | "ok" | "failed" | "cancelled") => void } = {};

export async function call<K extends CallName>(name: K, args?: Calls[K][0]): Promise<Calls[K][1]> {
  const run = async () => (simulated ? (await simulated).call(name, (args ?? {}) as any) : invoke(name, args as any)) as Promise<Calls[K][1]>;
  if (!jobs.has(name)) return run();
  const job = name as Job;
  jobWatch.tell?.(job, "running");
  return run().then((r) => (jobWatch.tell?.(job, job === "import_ready" && !r ? "cancelled" : "ok"), r), (e) => { jobWatch.tell?.(job, String(e) === "Cancelled." ? "cancelled" : "failed"); throw e; });
}

export function on<K extends keyof Events>(name: K, f: (e: Events[K]) => void): void {
  if (simulated) simulated.then((m) => m.on(name, f as any));
  else void listen<Events[K]>(name, (e) => f(e.payload));
}
