# Unnamed local coding agent (working title: Local Coding Agent)

A coding agent that runs entirely on your computer, as a desktop app and on the command line.

- **Open models, on your hardware.** It looks at the computer and picks a model that runs well. No account, nothing is sent anywhere.
- **A refusal switch.** Turn a model's refusals off and on per session, without reloading and without changing the model. The Studio builds the profile for any supported model on your own machine.
- **Protection that doesn't depend on the model.** Every file, command and connection is checked first. On Windows and Linux the operating system also *holds* commands: they can only change the project and have no network except through the guard.
- **Work you can trust and take back.** Every change is shown as a diff and can be undone, also changes made by commands. "Done" is checked by running the project's own tests.

Private, early-stage project. There is no product name yet and no public repository.

## Try it

On this machine a ready-to-run copy is in `dist\`. It keeps all its data in `dist\home`.

| What | How |
|---|---|
| Desktop app | `dist\agent-desktop.exe`, or the desktop shortcut **Local Coding Agent** |
| Demo | `.\scripts\demo.ps1 -Run` opens a fresh copy of a small broken project and gives the agent the task |
| Command line | `dist\agent.exe` in any project folder; `agent help` lists the commands. It shares sessions and the loaded model with the app |
| Start fresh | Delete `dist\home\settings.json` to walk through the first-start setup again |

Handy keys: `Ctrl+K` search and commands, `Ctrl+N` new session, `Ctrl+J` changes and activity, `Ctrl+B` sidebar, `@` mention a file, `/` commands, `Esc` stop.

## What works (2026-12-12)

| Area | What it does | How it was checked |
|---|---|---|
| Sessions | Grouped by project or time, searchable, pinned, archived, renamed; everything survives a restart; go back to any message, with or without the files | Unit tests; used in the running app |
| Working | Live transcript, steering while it works, plan (then carry it out) / ask first / work freely, file mentions, context meter, automatic condensing | Tests of the whole core with a scripted model; every control tried in the real app |
| Changes | Word-level diffs, approval with a preview, undo per file, per turn or for the session; your own later edits are never overwritten silently | Unit tests; undo tried in the app |
| Checks | Syntax errors are reported to the model the moment it writes them; the project's tests run before it may finish | Fixes a broken project 5 of 5 times, median 17 s ([benchmarks](docs/benchmarks.md)) |
| Refusal switch | Off, on or stronger per session; offers a retry when the model declines | Held-out test: refusals 99.7% → 0.9%, coding ability unchanged |
| Studio | Builds a profile for dense and mixture-of-experts models, shows the trade-off, compares answers side by side | Expert model (32 experts): 100% → 2.1% in 4 minutes |
| Protection | Rules for files, commands, sites; enforced sandbox; a test that tries to break out; a log of every decision | The self-test runs in the app; its known limits are listed below |
| Models | Catalog with hardware fit, your own GGUF files, Hugging Face search, other local engines (Colibri, LM Studio, Ollama, …) | Catalog and own files used; an external engine was used for the benchmark |
| Resources | The model loads while you type and unloads after 10 minutes unused; idle CPU about 0.1% of one core; a minimized window draws nothing | Measured, see [benchmarks](docs/benchmarks.md) |
| The eye (optional) | A companion made of the characters it reads, with a terminal look; see below | In the real app with a real model: over 50 checks, from selecting text while it is written to a package that breaks on purpose |

### The eye and the terminal look

An optional package of 134 KB. Install it under **Settings → Eye and terminal look**; it can be switched off or removed at any time, and then nothing of it is left on the page.

- **It shows what really happens.** It reads your request, follows the answer as it is written, looks at the step that runs, waits with you at a question, narrows when something is refused. Every number it shows comes from the core. It never looks busy when the agent isn't, and it is not a safety feature: questions and warnings look and work the same without it.
- **It stays out of the way.** It lives in the margin, behind the text, takes no clicks and no focus. Without enough room it becomes five characters in the status line. It dozes off after 45 seconds, leaves after 4 minutes, and withdraws while you scroll or select.
- **Every part has its own switch:** colours and font, status line, the eye, reading your request, following the answer, idle life, loose characters, low motion, and three sizes. Windows' own setting for less motion is respected.
- **Read again:** the small eye under an answer goes through it with you, word by word. `Esc` stops it.

## Known limits

- **Small models make mistakes.** On a 4 GB GPU the agent runs a 4B model. It fixes small, testable problems reliably. It can misread a request with several conditions, and tests don't catch what nobody tests.
- **Sandbox, Windows:** name lookups and pings are answered by Windows itself for every account, so a little data could leave that way; the guard asks before commands that do either. Commands can read (not change) other projects you opened in the app.
- **Encrypted traffic** is seen by site, not by content.
- **macOS** has not been tested and has no enforced sandbox yet. The desktop app has only been built for Windows. On Linux (Ubuntu 24.04 in WSL) the command line was tested: all tests, the sandbox with extra escape attempts, and a real task on the processor alone.
- **Studio on Linux and macOS:** its capture tool is only built for Windows so far.
- **Refusals are counted by typical phrases,** not judged by another model.
- **Selecting while an answer is written** keeps your selection, with one exception: if it ends inside a passage whose formatting isn't complete yet (say, an open `**`), it can get shorter when that passage is finished.

## Repository

| Path | What |
|---|---|
| `crates/core` | Everything that matters: engine and refusal switch, studio, agent loop, guard, history, undo |
| `crates/sandbox` | The enforced sandbox and its self-test; all security-critical system code |
| `crates/desktop` | Desktop app (Tauri); `ui/` is the interface (SolidJS, TypeScript) |
| `crates/cli` | The `agent` command |
| `packages/eye` | The optional eye and terminal look; its sources, font and licences |
| `assets/profiles` | Ready-made refusal profiles for exact model files |
| `bench/compare.py` | Repeatable comparison with other agents on the same model |
| `docs/` | [Architecture](docs/architecture.md), [decisions](docs/decisions.md), [benchmarks](docs/benchmarks.md), [licences](docs/licensing.md), [plan](docs/plan.md) |
| `spikes/`, `reports/`, `research_notes/` | Experiments and sourced research behind the decisions |

## Build

```powershell
cargo test -p agentcore -p agent-sandbox
npm --prefix crates\desktop\ui test
.\scripts\make-dist.ps1 -SeedDev
```

Needs Rust, Node.js and the Visual Studio build tools. `-SeedDev` reuses the engine and model already in `.dev\`. To work on the interface without the core, run `npm run dev` in `crates\desktop\ui` and open it in a browser; it then plays back a simulation (add `?eye` to the address to see the eye in it).
