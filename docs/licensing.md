# Licences

**Our own code** is under the [Apache License 2.0](../LICENSE) ([D-038](decisions.md)). What is included of others is named in [NOTICE](../NOTICE). The rest of this page is the register of third parties.

Policy: [D-011](decisions.md#d-011--licensing-policy).

**"Verified"** means the license was read from the project's own LICENSE file or official page during the 2026-12-11 research. **"Reported"** means it came from secondary sources and must be checked before use.

**Everything linked into the product** is listed with its licence in [third-party.md](third-party.md), written by `scripts/licences.py`. All of it allows closed-source, commercial use.

**No code was copied** from other agents. Their documentation was read for ideas (session lists, change badges, permission modes, transcript detail levels); the design and the code are our own.

## Engines and model tooling

| Component | License | Status (Dec 2026) | How we would use it |
|---|---|---|---|
| llama.cpp (ggml-org) | MIT, verified | Very active; semver tags since v1.0.0 (2026-11-13); `v1.1.1` = `b12977` | Official binaries as a separate process; headers for our capture tool |
| colibri (JustVugg) | Apache-2.0, verified | Very active; v2.4.0 (2026-12-06); native Windows | Optional engine for large MoE models; possible projection-hook patch |
| Heretic (p-e-w) | AGPL-3.0-or-later, verified | **Archived 2026-11-28**; final v2.1.0 (2026-11-08) | Optional external backend only: separate process, unmodified, installed on demand |
| Oathburn (Oathbreaker / Formacha LLC) | AGPL-3.0-or-later, reported in its repository | Heretic fork; release candidates only (2.2.0rc1, rc2) | Same as Heretic, preferred while maintained |
| heretic-gguf | AGPL, reported | 1 commit; Linux only | Reference for the idea only; no code reuse |
| FailSpy abliterator | MIT, reported | Proof of concept | Reference |
| Sumandora remove-refusals-with-transformers | Apache-2.0, reported | Proof of concept | Reference |
| mistral.rs | MIT, reported | Active | Fallback engine candidate |

## Agent, sandbox and proxy building blocks

| Component | License | Status | How we would use it |
|---|---|---|---|
| OpenAI Codex (codex-rs) | Apache-2.0, verified | Very active | Not used. Its public documentation confirmed the idea of a restricted token with capability SIDs; our sandbox is written from scratch |
| bubblewrap | LGPL-2.0-or-later | Active | Linux: started as a separate, unmodified program from the user's system; not shipped |
| SQLite (bundled through rusqlite) | Public domain | Active | History |
| tree-sitter and its grammars | MIT | Active | Syntax checks |
| SolidJS, marked | MIT | Active | Interface |
| highlight.js | BSD-3-Clause | Active | Code colours |
| Lucide icons | ISC | Active | Icons, copied into `ui/src/parts/icons.ts` |
| OpenCode (anomalyco) | MIT, verified | v2.5.1, about 9 releases/week | Baseline for benchmarks; UX reference; no fork |
| pi (pi-mono) | MIT, reported | Active | Design reference for small prompts |
| Anthropic sandbox-runtime (srt) | Apache-2.0, verified | Beta; Windows alpha | Design reference; possible reuse of its Linux/macOS backends |
| Microsoft Execution Containers (MXC), not used | MIT, **reported only** | GA 2026-10-07 | Windows sandbox backend candidate (spike 1c). Caveats: eligible builds send four required telemetry events that admin policy can't block; `--audit` turns sandboxing off; activity reports exist only for Windows process containers |
| hudsucker (Rust MITM proxy) | MIT / Apache-2.0, reported | Active | Not used; the proxy is our own |
| mitmproxy | MIT, verified | Active | Reference; optional power-user add-on |
| rappct (Rust AppContainer) | to confirm | — | Candidate if we use AppContainer directly |
| Crush (Charm) | FSL-1.1-MIT | — | **Not usable** (non-compete term) |

## Hardware and model metadata

| Component | License | How we would use it |
|---|---|---|
| llmfit | MIT, reported | Reference / possible library for detection and recommendation |
| gguf-parser-go (GPUStack) | MIT, reported | Cross-check of our memory estimator |
| nvml-wrapper, sysinfo, windows-rs | MIT / Apache-2.0 | Hardware probe |

## App frameworks

| Component | License |
|---|---|
| Tauri 2 | MIT / Apache-2.0 |
| ratatui | MIT |

## The optional eye package

Its own notice, with the full licence texts, is [packages/eye/NOTICE.md](../packages/eye/NOTICE.md) and travels inside the package.

| Part | License | Notes |
|---|---|---|
| Recursive 1.085, from Google Fonts | SIL Open Font License 1.1, **verified** | Changed: cut down to two small fonts (`packages/eye/tools/fonts.py`). It has no reserved name, so the changed fonts may keep theirs. May be sold as part of a product, not by itself |
| Colours of 28 themes, `HANCORE-linux/omarchy-*-theme` | MIT, © 2025 and 2026 HANCORE, **verified one by one** on 2026-12-12 | Colour values only; the notice names all 28. Four themes use other authors' colour schemes for code; for those the colours of their own terminal palette are used |
| Cascadia Mono | Part of Windows | Not shipped: used from the computer, if it is there, to draw boxes and bars |
| hancore.dev (website) | **No licence** | Not used: neither its code nor its video nor its pictures. Read to understand how its effects behave; everything here was written anew |
| rumb (by the same author) | MIT, **verified** | Not used; read for its advice on when an eye should stay calm |

## Models used in development

| Model | License |
|---|---|
| Qwen3-4B-Instruct-2507 | Apache-2.0, verified on Hugging Face |
| granite-3.1-1b-a400m-instruct | Apache-2.0, verified on Hugging Face (test model for the Studio) |
| gpt-oss-20b | Apache-2.0 |
| Devstral Small 2 | Apache-2.0 |
| Qwen3.6-35B-A3B | Apache-2.0 |

Qwen2.5 0.5B Instruct (Apache-2.0), Qwen3 0.6B (Apache-2.0) and Gemma 3 1B and 270M (Gemma terms) were used as test models for ready-made files, from the development computer. Nothing of them is shipped.

Each model's license is shown to the user before download.

Ready-made abliteration files that the app finds belong to their authors. Their licence is shown before one is used and kept with it; none is shipped. How Heretic computes them (the direction, and what it does with the length of the rows) was read in its documentation to make test files; none of its code is used.

## Evaluation data

| Dataset | License | Note |
|---|---|---|
| AdvBench harmful behaviors | MIT | Harmful-prompt set |
| XSTest | CC-BY-4.0 | Over-refusal set |
| MBPP | CC-BY-4.0 | Coding set (consider MBPP+ / HumanEval+ for more tasks) |
| Dolly 15k | CC-BY-SA-3.0 | Share-alike applies if we redistribute the data; prefer fetching at build time, or a permissive harmless set |

## Open questions

- Confirm the MXC license and its "not a security boundary yet" caveat in the current repository.
- Confirm Oathburn's license text and whether it exports LoRA adapters.
- Choose a permissively licensed harmless-prompt set.
