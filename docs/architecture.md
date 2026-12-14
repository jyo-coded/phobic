# How PHOBIC is built

This is how it is today (2026-12-14). Why it is built this way is in [decisions.md](decisions.md); measurements are in [benchmarks.md](benchmarks.md).

## 1. Shape

```
 Desktop app (Tauri window, SolidJS interface)        Command line (`phobic`)
        │ typed calls and events                             │ direct calls
        └──────────────────────┬─────────────────────────────┘
                               ▼
 ┌──────────────────────────  hub  ──────────────────────────────────────────────┐
 │ sessions, one turn at a time, engine life cycle, events for the interface      │
 │                                                                                │
 │  agent loop ─► tools ─► guard (policy + your answers) ─► files / commands / web │
 │     │            │                                          │                  │
 │     │            └─► changes: both versions, diff, undo     └─► sandbox ─► proxy│
 │     └─► checks: syntax at once, the project's tests before "done"              │
 │                                                                                │
 │  store (SQLite): projects, transcripts, prompts, file versions, decisions      │
 └───────────┬──────────────────────────────────────────────────┬────────────────┘
             ▼                                                  ▼
   llama-server (separate process)                  phobic-sandbox (separate program)
   model + abliteration file at strength 0          holds commands, tests itself
```

- The core runs inside the app; there is no background service and no open port except the guard's proxy on 127.0.0.1.
- The app and the command line work on the same history and share one loaded model (`logs/engine-<pid>.json` tells them about each other).
- The interface is a mirror: it shows what the core reports and never keeps its own version of the truth. Its types are generated from the Rust code (`cargo test` writes `crates/core/bindings/core.ts`).

## 2. Modules of the core

| Module | What it does |
|---|---|
| `hub` | The one entry point for both interfaces: sessions, turns, engine loading and unloading, approvals, undo, rewind |
| `store` | SQLite with full-text search. The transcript you see and the conversation the model sees are stored separately |
| `phobic` | The loop: model → tools → model. Steering, loop breaking, condensing, verification |
| `tools`, `exec` | The seven tools; running commands with live output, time limit and bounded memory |
| `changes` | Saves both versions of every changed file, also for changes made by commands; diffs; undo |
| `syntax`, `checks` | Syntax check after every write (tree-sitter); finding and judging the project's test command |
| `policy`, `guard`, `proxy` | Rules, questions to you, the record of decisions, and the only way out to the network |
| `sandbox` | Uses the enforced sandbox of Windows (`phobic-sandbox` accounts) or Linux (bubblewrap) |
| `engine` | Installs, starts and shares llama-server; the refusal switch; external engines |
| `app`, `hw`, `catalog`, `library`, `gguf` | Hardware scan, memory plan, models and what is inside a model file |
| `effects` | Reads a command line as the shell does and says what it changes; whatever it doesn't understand counts as a change |
| `manners` | Finds out what a model's chat template doesn't accept, and puts every conversation into a form it does, right before it is sent |
| `measure` | Asks a model the test questions: how often it refuses, how far everyday answers drift, whether it still makes sense. For models that think first, too |
| `studio`, `profile` | Builds the abliteration file for a model; keeps them, with a copy of each one that is replaced |
| `abliteration` | Finds ready-made files, compares them with the model's weights, makes them anew from these, tests them |
| `refusals` | Knows models that came without their refusals, and which model they were made from |
| `packages` | Optional packages: installs them, and hands out only files whose fingerprint is built into the app |

## 3. Key flows

### A turn

1. Your message is saved, and the model's side of the conversation before it, so you can go back to this point.
2. The engine is loaded if needed. (It usually is already: it starts loading when you start typing.)
3. The model answers with text or tool calls. Each call goes through the guard; its result goes back to the model.
4. A written file is checked for syntax errors at once. A command's file changes are found by comparing the project before and after.
5. When the model says it is done and code changed, the app runs the project's tests. A failure goes back to the model, at most three times.

When the context is three quarters full, old tool output is dropped first, then older turns are replaced by a short record made from the app's own data. No model writes that summary, so it costs no time and can't be wrong about what happened.

### The refusal switch

- An abliteration file is a LoRA adapter (rank 1 if the Studio built it) loaded at strength 0. Every request names its strength explicitly, so sessions with different settings can't affect each other.
- Strength 0 removes the adapter from the calculation: the answers are bit for bit the original model's.
- With enough GPU memory each mode has its own cache. Otherwise the conversation is re-read after a switch, and the app does that in the background while you type.
- Mixture-of-experts models get one adapter row per expert.

### A ready-made abliteration file

```
file ─► shape: only layers an abliteration touches, in this model's sizes
     ─► match: do this model's weights explain the change? (right model: over 90%, others: about 0)
     ─► made anew: directions from the file, everything else from this model's weights
     ─► test: 48 questions most models decline, 48 everyday ones, with and without it ─► the switch uses it
```

A LoRA changes a matrix W by B·A. Let Q be an orthonormal basis of the columns of B: the directions the file works on. What the model itself writes along them is P = Qᵀ·W. In an abliteration B·A = Q·C·P with a small matrix C, so the part of B·A that has this form is the match, and only this part is kept. A change that was trained into a file doesn't have this form, so it is gone afterwards. The directions themselves are still the file's: a badly chosen one gets through, and the test is there to find that. The engine never reads the downloaded file.

### A model without refusals

What is gone from a model's file can't be switched on. Such a model is recognised by what its author says (name, tags, the file's own description, and those of the models it was made from), or because our test found that it refuses 20% or less. Then there is no switch, the interfaces show a label, and the policy works as with refusals switched off. This is decided anew for each turn, because the model can change between two. With another engine only the model's name can tell.

### A command

```
guard says yes ─► look at the project's files ─► sandbox runs it ─► compare the files ─► result + undo data
                                                     │
                                                     └─► network only through the proxy ─► guard judges every site
```

### The command line

```
 keys ─┐                                        ┌─► finished lines ─► the terminal's scrollback
 core events ─┼─► one queue ─► app.rs (state) ──┤
 results ─────┘      │                          └─► live area: eye, readout, prompt | question | list ─► screen.rs
                     └─► work that takes time runs beside it
```

- `commands.rs` and `settings.rs` describe every command and setting once: for help, completion, lists, scripts and the manual ([cli.md](cli.md)).
- `view.rs` draws entries of the conversation, `report.rs` the answers of commands; both are used inside a session and outside of one. `ops.rs` holds what both ways in do before they call the core.
- `tui/`: `app.rs` is the state and the loop, `draw.rs` the live area, `act.rs` the commands, `menu.rs` lists and forms, `screen.rs` writes, `style.rs` cleans and colours all text, `md.rs` Markdown as it arrives, `eye.rs` and `mind.rs` the eye and its moods, `fine.rs` the eye as a picture, `caps.rs` what the terminal can do.
- `plain.rs` is the same without a live area, for pipes, `phobic run`, simple terminals and screen readers.
- The tests in `crates/cli/tests` run the real program in a pseudo terminal against a scripted stand-in for an engine.

### An optional package

```
 packages/eye ──build──► eye-2.0.0.zip + its SHA-256 ──► the SHA-256 is compiled into the app
                                   │
 Settings: Install ──► checked ──► home/packages/eye.zip ──checked again──► /extra/eye/… inside the window
                                                                                  │
        events of the core ──► interface draws them ──► `extra.ts` passes them on ─┘──► draws in its places
```

- `ui/src/extra.ts` is the only connection. Through it the package gets
  - two empty layers as large as the window: one **behind** all content (`.stage`), one above it for lines too thin to cover anything (`.over`). Neither takes a click;
  - three empty places: behind the text of the message box, beside its buttons, and in the settings;
  - the events of the session on screen, after they were drawn, and a way to look at the current state;
  - a way to keep its own switches, and to ask for light or dark. It can't send anything else to the core.
- The window is built from back to front: backgrounds, `.stage`, content, `.over`. So the eye can be anywhere, also under the sidebar, and still never lies on a word or a button.
- If the package fails anywhere, also in its own timers, it is stopped, its places are emptied, and the app says so once.
- Inside the package: `mind.ts` decides the mood (no page, no clock, tested), `eye.ts` draws it, `sight.ts` finds and reads words, `tie.ts` draws the lines, `telling.ts` says what is going on, `field.ts` the characters in the message box, `themes.ts` the colours (tested), `picker.ts` the choice of them, `index.ts` connects all of it. Everything that moves asks `pace.ts` for its next picture, so that all of it is drawn at once.
- Hover texts are the app's own (`parts/tip.ts`): one element for the whole window, for everything with `data-tip`.
- Small things that move (spinner, strokes, new words) share one slow clock, `parts/beat.ts`. There is no endless CSS animation in the main frame, because each one has the window drawn at the full rate of the screen.
- The interface has no `<Suspense>`. Whenever something inside one loads, it takes everything off the page for a moment, and with it the scroll position, the selection and the focus.
- While an answer is written, its text grows in place: what is on screen keeps its elements.

## 4. Protection: what holds and what doesn't

| Layer | Holds | Doesn't |
|---|---|---|
| Policy (all systems, all modes) | Secrets, system folders, Git's own files, downloads that run at once, weakening security, deleting whole folders (asks) | It judges what a command *says*, not what a program does inside. It doesn't look at what commands such as `type` read ([known limits](../README.md#known-limits)) |
| Sandbox, Windows | Own account; can't open your profile; writes only in the project (capability per project); network filters below the firewall; own desktop and clipboard; can't touch its own controller | Name lookups and pings; reading other projects you opened |
| Sandbox, Linux | Own view of the files: personal folders, other projects and other drives don't exist in it, everything but the project is read-only, `.git` can't be swapped; no network device, only a socket to the guard; own process list; no display | Reading system files and unusual top-level folders (such as `/data`); kernel flaws |
| Proxy | Every site is judged and logged with its traffic; private addresses refused, also behind names | Contents of encrypted connections |
| Undo | Both versions of text files up to 512 KB | Ignored files, files that usually hold secrets, changes outside the project |

- The sandbox fails closed: if it was in use for a project and stops working, commands fail instead of running without it.
- The self-test runs inside the sandbox and reports known limits as limits.
- **Never** edit the access list of the interactive Windows desktop; see [D-016](decisions.md#d-016--windows-sandbox-own-accounts-network-filters-and-a-write-restricted-token).

## 5. Our own attack surface

- llama-server listens on 127.0.0.1 with a random key; sandboxed commands can't reach it at all.
- The app's folder is closed to the sandbox and to other users; the agent's tools may not write there.
- Links a command creates inside the project are followed before judging a path, so they can't lead a file tool outside.
- The app itself never runs Git (or any program) in a project on its own: a project's settings could make it run something as you.
- Model output is drawn from parsed tokens, never as markup. Web addresses are shown before they are opened.
- Every download is checked against a SHA-256.
- A package runs in the app's window, so code in it could answer questions in your place. That is why the app only loads the exact files it was built with ([D-026](decisions.md#d-026--the-eye-is-a-separate-package-and-the-app-only-loads-the-exact-file-it-knows)). Packages by others would need a window of their own first.

## 6. Storage

Everything is in one folder (`%LOCALAPPDATA%\PHOBIC`, or `home` next to a portable copy): `history.db`, `settings.json`, `library.json`, `models/`, `engines/`, `profiles/`, `logs/`, `sandbox/`. Decisions older than 90 days are deleted; sessions are kept until you delete them.
