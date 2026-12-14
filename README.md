# PHOBIC

**A coding agent that runs entirely on your own computer, as a desktop app and in the terminal.**

![The eye of PHOBIC in the four states of the refusal switch](docs/images/eye.png)

- **Open models, on your hardware.** It looks at the computer and picks a model that runs well. No account, nothing is sent anywhere.
- **A refusal switch.** Turn a model's refusals off and on per session, without reloading and without changing the model. What the switch needs is a small abliteration file, which the Studio builds on your own machine or takes from somebody else after checking and testing it. For models that came without their refusals the app says so instead of showing a switch that can't work.
- **Protection that doesn't depend on the model.** Every file, command and connection is checked first. On Windows and Linux the operating system also *holds* commands: they can only change the project and have no network except through the guard.
- **Work you can trust and take back.** Every change is shown as a diff and can be undone, also changes made by commands. "Done" is checked by running the project's own tests.

Early-stage project: expect rough edges, and read the [known limits](#known-limits) before you trust it with something important. Windows is where it is developed and tested; the command line also runs on Linux.

![The desktop app](docs/images/desktop.png)

![The command line in Windows Terminal](docs/images/terminal.png)

## Install it: the command line, the desktop app, or both

Download what you want from [Releases](https://github.com/jyo-coded/phobic/releases). Each package is complete without the other:

| Package | What you get | Size |
|---|---|---|
| `phobic-cli-…-windows-x64.zip` | `phobic` and `abl` in every terminal | 10 MB |
| `phobic-desktop-…-windows-x64.zip` | **PHOBIC** in the start menu | 12 MB |

Unpack one and double-click `Install.cmd`: no admin rights, nothing outside of your own user account. If both are installed they share sessions, settings and models. Windows' list of installed apps removes either one; the other and your data stay. On a computer without Microsoft's C++ runtime (the model engine needs it) or WebView2 (the window needs it), the installer says so and offers to get them from Microsoft.

The packages aren't signed yet, so Windows may warn when a downloaded one is started. `SHA256SUMS` beside them lets you check that a download is what we built.

To make them yourself (see [Build](#build) for what that needs), run `.\scripts\package.ps1`; they end up in `release\`. `.\scripts\test-install.ps1` then installs, updates and removes both in folders made for it.

## Try it without installing

`.\scripts\make-dist.ps1` puts a ready-to-run copy into `dist\`. It keeps all its data in `dist\home`.

| What | How |
|---|---|
| Desktop app | `dist\phobic-desktop.exe` |
| Demo | `.\scripts\demo.ps1 -Run` opens a fresh copy of a small broken project and gives PHOBIC the task |
| Command line | `dist\phobic.exe` in any project folder. An interactive interface with the same features, settings, sessions and loaded model as the app: [docs/cli.md](docs/cli.md). |
| Start fresh | Delete `dist\home\settings.json` to walk through the first-start setup again |

The folder button in the message box shows which folder a session works in and takes you to another one.

Handy keys: `Ctrl+K` search and commands, `Ctrl+N` new session, `Ctrl+J` changes and activity, `Ctrl+B` sidebar, `@` mention a file, `/` commands, `Esc` stop. Drag the edge of the sidebar to make it wider; double-click it for the usual width.

## What works (2026-12-14)

| Area | What it does | How it was checked |
|---|---|---|
| Sessions | Grouped by project or time, searchable, pinned, archived, renamed; everything survives a restart; go back to any message, with or without the files | Unit tests; used in the running app |
| Working | Live transcript, steering while it works, plan (then carry it out) / ask first / work freely, file mentions, context meter, automatic condensing | Tests of the whole core with a scripted model; every control tried in the real app |
| Changes | Word-level diffs, approval with a preview, undo per file, per turn or for the session; your own later edits are never overwritten silently | Unit tests; undo tried in the app |
| Checks | Syntax errors are reported to the model the moment it writes them; the project's tests run before it may finish | Fixes a broken project 5 of 5 times, median 17 s ([benchmarks](docs/benchmarks.md)) |
| Refusal switch | Off, on or stronger per session; offers a retry when the model declines | Held-out test: refusals 99.7% → 0.9%, coding ability unchanged |
| Studio | Builds the abliteration file for dense and mixture-of-experts models, shows the trade-off, compares answers side by side | Four model families, among them an expert model (32 experts): 100% → 2.1% in 4 minutes |
| Ready-made abliteration files | From Hugging Face or from a file. One is compared with the weights of your copy of the model, made anew from them, and tested before the switch uses it | Files made here with Heretic's recipe: 94% → 2% on a copy with another compression; wrong, trained and damaging files are turned away. One published file tried so far: 94% → 0% on a model that thinks first (Qwen3.5 0.8B) |
| Models without refusals | Recognised by name, tags and file, or by a test. No switch, a label, a way to the original, and the guard's stricter rules | Tests of the core; an altered model in both real apps; the search for originals against the real Hugging Face |
| Protection | Rules for files, commands, sites; enforced sandbox; a test that tries to break out; a log of every decision | The self-test runs in the app; its known limits are listed below |
| Models | Catalog with hardware fit, your own GGUF files, Hugging Face search, other local engines (Colibri, LM Studio, Ollama, …) | Catalog and own files used; an external engine was used for the benchmark |
| Resources | The model loads while you type and unloads after 10 minutes unused; idle CPU about 0.1% of one core; a minimized window draws nothing | Measured, see [benchmarks](docs/benchmarks.md) |
| The eye (optional) | A hunter's eye made of the characters it reads, 28 themes and a terminal look; see below | Over 100 checks with a real mouse and keyboard; questions, refusals and a real answer in the real app |

### The eye and the terminal look

An optional package of 130 KB. Install it under **Settings → Look and motion**. It can be switched off or removed at any time, and then nothing of it is left on the page.

- **28 themes.** The button in the message box opens them: type to filter, the arrow keys show each one at once, `Enter` keeps it, `Esc` brings back the old one. `/theme` and `Ctrl+K` open the same box. Whatever the theme, allowed stays green, asking yellow, refused red and "refusals off" orange, and all text can be read.
- **A hunter's eye.** Half-shut lids, a slit, an iris that burns. It reads your request, follows the answer as it is written, looks at the step that runs, goes wide when a question waits for you and turns red for a moment when something is refused.
- **Its colour is the refusal switch:** hazel green while refusals are on, amber when they are off, red-orange when they are off and stronger, grey when nothing is known (no model yet, or one in another engine). It shows what really happens, not what a button says, and it is the same in the terminal. Words say it as well, so nothing depends on seeing colours.
- **Put it where you like.** Drag it anywhere in the window, pull its corner to resize it, double-click to send it back, or right-click for a menu. The settings do the same with the keyboard. It stays behind the text and steps back where words lie over it.
- **A line to your pointer,** and the iris goes with it wherever you move. When the mouse rests for three seconds, the eye looks straight at you until it moves again. While PHOBIC works it looks back at the work as soon as you rest, and the line grows faint. A readout on a thread above the eye shows where the pupil is, the last bytes that really came from the model, and how many in each tenth of a second. Nothing in it is made up.
- **Read it again:** the small eye under an answer goes through it with you. The words fly into the eye and come back glowing a few seconds later. You can scroll, select and copy meanwhile; the text itself is never touched. `Esc` stops it. The menu of a session does the same with the whole conversation.
- **Characters in the message box** lie faintly behind your text and light up around the pointer or a finger.
- **Every part has its own switch,** and one for low motion. Windows' own setting for less motion is respected.

It never looks busy when PHOBIC isn't, it takes no focus, and it is not a safety feature: questions and warnings look and work the same without it.

## Known limits

- **Small models make mistakes.** On a 4 GB GPU PHOBIC runs a 4B model. It fixes small, testable problems reliably. It can misread a request with several conditions, and tests don't catch what nobody tests.
- **Sandbox, Windows:** name lookups and pings are answered by Windows itself for every account, so a little data could leave that way; the guard asks before commands that do either. Commands can read (not change) other projects you opened in the app.
- **Reading with commands:** in every mode, commands such as `type` and `cat` may read files outside your project without a question, except for places that usually hold secrets. The file tools ask first. The enforced sandbox limits what a command can see.
- **Encrypted traffic** is seen by site, not by content.
- **macOS** has not been tested and has no enforced sandbox yet. The desktop app has only been built for Windows. On Linux (Ubuntu 24.04 in WSL) the command line was tested: all tests, the sandbox with extra escape attempts, and a real task on the processor alone.
- **Studio on Linux and macOS:** its capture tool is only built for Windows so far.
- **Refusals are counted by typical phrases,** not judged by another model. A small model that changes the subject politely counts as one that answers.
- **Models that think before they answer** are tested with and without thinking. One that really refuses has been through the Studio and an import so far (Qwen3.5 0.8B).
- **Ready-made abliteration files** can only be used in GGUF form. Many are published for PyTorch (`.safetensors`) instead.
- **Selecting while an answer is written** keeps your selection, with one exception: if it ends inside a passage whose formatting isn't complete yet (say, an open `**`), it can get shorter when that passage is finished.

## Repository

| Path | What |
|---|---|
| `crates/core` | Everything that matters: engine and refusal switch, studio, agent loop, guard, history, undo |
| `crates/sandbox` | The enforced sandbox and its self-test; all security-critical system code |
| `crates/desktop` | Desktop app (Tauri); `ui/` is the interface (SolidJS, TypeScript) |
| `crates/cli` | The `phobic` command |
| `packages/eye` | The optional eye and terminal look; its sources, font and licences |
| `assets/profiles` | Abliteration files that ship with the app, for exact model files |
| `bench/compare.py` | Repeatable comparison with other agents on the same model |
| `docs/` | [Architecture](docs/architecture.md), [decisions](docs/decisions.md), [benchmarks](docs/benchmarks.md), [licences](docs/licensing.md), [plan](docs/plan.md) |
| `assets/eye.json` | The colours of the eye, for both programs |
| `spikes/`, `reports/`, `research_notes/` | Experiments and sourced research behind the decisions |

## Build

```powershell
cargo test -p phobic-core -p phobic-sandbox
npm --prefix crates\desktop\ui test
.\scripts\make-dist.ps1
```

Needs Rust, Node.js and the Visual Studio build tools. The app downloads the model engine (llama.cpp) and a model when it is first started. Building abliteration files needs a small extra program, `capture.exe`, which `spikes\toggle\capture\build.py` makes; `package.ps1` asks for it. To work on the interface without the core, run `npm run dev` in `crates\desktop\ui` and open it in a browser; it then plays back a simulation (add `?eye` to the address to see the eye in it).

## Used it before it was called PHOBIC?

Then it was the "Local Coding Agent", with the command `agent`. Nothing is lost: the new installer replaces the old version, your sessions, settings and models are used where they are, and `agent`, `AGENT_HOME` and `agent.home` go on working. A sandbox that is already set up stays valid ([D-037](docs/decisions.md)).

## Licence

[Apache License 2.0](LICENSE). It covers the code, not the name PHOBIC. What others made and what is included of it is listed in [NOTICE](NOTICE), the libraries in [docs/third-party.md](docs/third-party.md), and how we choose them in [docs/licensing.md](docs/licensing.md). Models and abliteration files you download belong to their makers and have licences of their own; the app shows them first.

With refusals off, a model answers what its makers trained it to decline. What you do with the answers is your responsibility.
