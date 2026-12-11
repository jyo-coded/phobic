# Unnamed local coding agent (working title: Local Coding Agent)

A coding agent that runs entirely on your computer, as a desktop app and a CLI.

- **It runs open models locally,** chosen to fit your hardware.
- **It can switch a model's refusals off and on, per task, in about a second.** No reload is needed, and the original model is never changed.
- **A protection layer checks every action before it happens:** every file read and change, command, web request, and connection made by commands the agent runs. It stays on in every mode, and gets stricter with refusals off.

Private, early-stage project. There is no product name yet and no public repository.

## Try it

On this machine a ready-to-run portable copy lives in `dist\`. It keeps all its data in `dist\home`.

| What | How |
|---|---|
| Desktop app | Double-click `dist\agent-desktop.exe`, or the desktop shortcut **Local Coding Agent** |
| Open a project | Click **Open project folder** at the top, then type a task, e.g. *"The tests fail. Fix the code so they pass."* |
| Refusals switch | **Refusals: On / Off** in the top bar. *Recommended* (1.0) and *Strong* (1.125) strengths come from measured tests ([spike report](spikes/toggle/reports/spike-1a.md)) |
| Studio | **Studio** in the top bar: the profile's report card, and **Build a new profile** (about 10–20 minutes on a 4 GB GPU). `agent studio` does the same in the CLI |
| Demo | `.\scripts\demo.ps1 -Run` opens a fresh copy of the demo project and gives the agent a task |
| Guard history | **Guard** in the top bar: every allowed, asked and blocked action, with the reason |
| CLI | `dist\agent.exe` in any project folder. `agent help` lists the commands; `agent run "task"` does one task |
| Start fresh | Delete `dist\home\settings.json`: the app then walks through setup again (purpose → hardware check → recommended model → download) |

A demo project with failing tests is in `.dev\demo\textstats` (copy it before letting the agent change it).

## What works today (2026-12-12)

| Area | Status | Evidence |
|---|---|---|
| Guided setup | Purpose question, consent-gated hardware scan, model recommendation for this machine, verified downloads | `crates/core/src/{hw,catalog,app}.rs` + tests |
| Engine | Stock llama.cpp `v1.1.1`, downloaded from GitHub and SHA-256 verified; memory plan picks context and placement | `engine.rs`, `app.rs` |
| Refusal toggle | Per-request, no reload; one cache slot per mode when VRAM allows | Spike 1a held-out: refusals 99.7% → 0.9% at strength 1.0; coding unchanged (MBPP 70.3% → 71.0%); strength 0 bit-identical |
| Studio (in-app profile building) | Native Rust: GGUF reader (dequantization verified against gguf-py), candidate adapters, scoring, strength sweep. Dense models | Rebuilt the Qwen3-4B profile in 10 minutes and picked the same layer as the spike |
| Coding agent | Files, search, PowerShell commands, web fetch; ~850-token prompt; prompt cache reuse; loop breaking; verify-after-edit | Fix-the-failing-tests task: 2/2 in 31–48 s on a 4 GB GPU. Build-from-scratch: 1/3, limited by the 4B model's test writing ([benchmarks](docs/benchmarks.md)) |
| Protection layer | Policy engine (paths, commands, URLs, hosts) + approvals + egress proxy + event log | 16 policy unit tests; red-team run: SSH key, `.env`, cloud metadata and an unknown-host connection were all stopped |
| Desktop app | Tauri 2, ~70 MB RAM; onboarding, chat, toggle, approvals, Guard panel | Ran the demo task end to end |
| CLI | setup, interactive, `run`, `guard`, `status`, `models` | Same runs |

## Not done yet

The honest list. Details in [docs/plan.md](docs/plan.md).

- **Studio for mixture-of-experts models:** they need 3-D adapters. Dense models work today.
- **Judged refusals:** the Studio judges refusals by phrase markers; a model-judged check would be more accurate.
- **Baseline benchmark:** a measured comparison against OpenCode on the same model is still to run.
- **Network enforcement:**
  - **Proxy coverage.** Commands reach the network through the guard's proxy only if they honor proxy settings. An OS-level block of every other route (Windows: a sandbox account plus firewall rule, one admin step) is the next security milestone.
  - **HTTPS contents.** Encrypted traffic is seen by host, not by content.
- **Platforms and engines:**
  - **Windows only so far.** macOS and Linux sandboxes come later.
  - **Large MoE models.** colibri as an engine for them is still to come.

## Repository map

| Path | What |
|---|---|
| `crates/core` | Core library: hardware, catalog, downloads, engine + toggle, policy, guard, proxy, Job Objects, tools, agent loop, GGUF + Studio |
| `crates/cli` | `agent` command-line app |
| `crates/desktop` | Tauri desktop app (`ui/` is the interface) |
| `assets/profiles` | Ready-made refusal profiles for exact model files |
| `spikes/toggle` | The measured refusal-toggle experiment (capture tool, profile builder, gates, evaluation) |
| `scripts/make-dist.ps1` | Builds the portable app folder |
| `scripts/demo.ps1` | Opens the app on a fresh copy of the demo project |
| `docs/` | [Assessment](docs/assessment.md), [architecture](docs/architecture.md), [plan](docs/plan.md), [decisions](docs/decisions.md), [licensing](docs/licensing.md), [benchmarks](docs/benchmarks.md), [old-attempt review](docs/old-attempt-review.md) |
| `reports/`, `research_notes/` | Sourced research behind the decisions |

## Build

```powershell
cargo test -p agentcore
.\scripts\make-dist.ps1 -SeedDev
```

`-SeedDev` reuses the already-downloaded engine and model from `.dev\`.

## Ground rules

- Work happens only in this folder. `C:\JyoBuilds\Coding Agent` is read-only.
- Nothing is named or published until the owner decides.
- Every speed or quality claim needs a measured row in `docs/benchmarks.md`.
