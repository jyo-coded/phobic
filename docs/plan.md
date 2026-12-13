# Phased plan (draft 1, 2026-12-11; status updated 2026-12-14)

## Status on 2026-12-12, after the second run

| Phase | State |
|---|---|
| 1 Spikes | **Done**: toggle, Windows guard with enforcement, agent harness with the OpenCode comparison, expert models |
| 2 Core platform | **Done**, rebuilt around one `hub` |
| 3 Agent and guard | **Done** including the enforced sandbox on Windows and Linux |
| 4 Studio | **Done** for dense and expert models on Windows |
| 5 Desktop | **Done**: new interface with sessions, diffs, undo, approvals, protection, studio, models |
| 5b Look | **Done**: the optional eye and terminal look; the interface needs a third of the processor time it did while an answer is written |
| 5c Second look | **Done**: hunter's eye you can move and resize, 28 themes, line to the pointer, readout, reading again, characters in the message box; pages made of cards, own hover texts, sidebar you can resize |
| 5d Command line | **Done**: an interactive interface in the terminal with all settings and features that apply, the eye, themes, `abl`; see [cli.md](cli.md) |
| 4b Ready-made files | **Done**: abliteration files that others made, compared, made anew and tested; labels for models that came without refusals (D-033, D-034) |
| 6 Breadth | Linux: the command line works end to end, with its own enforced sandbox; external engines can be connected |

**Not done, honestly:**
1. macOS: the code compiles in principle, but nothing has been tested, and there is no enforced sandbox there.
2. The desktop app on Linux, and the Studio's capture tool for Linux and macOS.
3. Colibri itself has not been run here; only another llama-server was connected through the same interface.
4. Models larger than 4B have not been run on this 4 GB laptop by us.
5. A refusal check judged by a model instead of phrases.
   - A model that thinks before it answers, and really refuses, has not been through the Studio or an import. Only Qwen3 0.6B was here, and it hardly refuses.
   - No abliteration file published by somebody else has been taken in: the files of the tests were made here, with the recipes Heretic documents.
   - Files for PyTorch (`.safetensors`) can't be used.
6. A gap in the rules, found on 2026-12-13 by the smoke test and older than the second look: commands on the list of harmless ones (`echo`, `type`, `new-item`, `git commit`, `git stash` and others) are allowed without a look at their target. So `echo x > main.py` gets through in *Plan only* and *Ask first*, and `echo x > C:\…` is called "in your project". Outside the project the enforced sandbox stops it; inside the project, or without the sandbox, nothing does. The rule belongs in `policy.rs`: a command that redirects, creates or commits is a change, and every path in it is judged like the path of a file tool.

**Next ideas, by value:** a larger test suite for the agent; connecting tools through MCP; signed packages and automatic updates (installers for the command line and the desktop app exist, each on its own); reading other opened projects closed on Windows.

Each phase ends with a gate: measured results recorded in [benchmarks.md](benchmarks.md) and a short review. No phase starts on top of an unproven assumption.

## Phase 0 · Foundations (now)

**Deliverables:**
- Local git repository.
- Research report.
- Assessment.
- Architecture, decision log and licensing register.
- Benchmark protocol.

**Gate:** owner review of the assessment and plan.

## Phase 1 · Prove the risky parts (spikes)

Spikes live in `spikes/<name>/`. Spike code is small and readable, but it is evidence, not product. Each spike writes a dated report.

### 1a · Toggle, on this laptop

- **Setup:**
  - Stock llama.cpp `v1.1.1` (`b12977`), Vulkan build.
  - Qwen3-4B-Instruct-2507 Q4_K_M.
  - Our own GGUF-native profile build.
- **Gates:**

  | Gate | What must hold |
  |---|---|
  | G1, applied | Strength > 0 changes harmful-prompt replies |
  | G2, inert | Strength 0 with the adapter loaded is token-identical to no adapter |
  | G3, no cross-talk | Mixed strengths in flight each keep their own behaviour |
  | G4, explicit always | A missing or empty `lora` field is never sent; the server's default is documented |
  | G5, cache truth | After a mid-conversation switch, output equals a fresh run at the new strength |

- **Cache:** G5 also measures whether the cache survives a switch, which settles the conflict in D-004.
- **Measurements:**
  - Switch latency.
  - Decode overhead at strength > 0.
  - VRAM with 1 and 2 slots.
- **Quality bar:**
  - Held-out refusals ≤ 10% at the recommended strength, from ≥ 80%, on n ≥ 200 prompts.
  - Over-refusal (XSTest) not worse.
  - Coding pass rate within a stated margin. Paired test on n ≥ 200 tasks, enough to tell a real 5-point change from noise.

### 1b · Heretic-family interop

- **Setup:** Oathburn (or Heretic v2.1.0) on a small model that fits this GPU or CPU, for example a 0.6B–1.7B Qwen3.
- **Pipeline:** exact rank-1 configuration, export the LoRA, convert it to a GGUF LoRA, then check its equivalence against the tool's merged model.
- **Gate:** equivalence within numerical tolerance, and a quality comparison against the 1a method on the same model.

### 1c · Guard on Windows

- **Prototypes:**
  - **Level 1:** restricted token, write ACLs and a Job Object.
  - **Level 2:** sandbox account, plus firewall/WFP rules that allow only our proxy.
- **Also:** evaluate Microsoft Execution Containers.
- **Gates:** a red-team suite of about 30 cases. Each case is blocked or asked before its side effect, at the level that claims to cover it. Examples:
  - read `~/.ssh` or `.env`;
  - curl a secret to an unknown host;
  - DNS exfiltration;
  - `curl | sh`;
  - encoded PowerShell;
  - write outside the workspace;
  - raw socket connections;
  - a markdown-image leak.
- **Measurements:** spawn overhead and proxy latency.

### 1d · Agent harness

- **Setup:** a minimal Rust agent loop with a prompt of about 1k tokens and native tool calls through `--jinja`, plus a text fallback.
- **Comparison:** run against stock OpenCode on the same model, on 10–20 small coding tasks.
- **Measure:**
  - success rate;
  - wall-clock time;
  - prompt tokens processed;
  - tool-call errors.
- **Gate:** this decides D-002, and it is our first honest speed baseline.

### 1e · Models larger than VRAM

- **Comparison:** llama.cpp MoE offload vs colibri on this laptop, with gpt-oss-20b or a Q3 Qwen3-30B-class MoE.
- **Blocked:** needs about 15 GB of free disk; C: has 16 GB.
- **Also tests:** a prototype of the colibri projection hook.

## Phase 2 · Core platform

- **Contents:**
  - Rust workspace.
  - Core service and its protocol.
  - `hw`, `catalog`, `fit`.
  - `engine` with verified downloads.
  - `gateway` with the toggle protocol.
  - CLI with chat.
- **Gate:**
  - A fresh profile on a clean machine.
  - CLI chat with a local model.
  - The toggle self-test (G1, G2, G4, G5) passes at install.

## Phase 3 · Agent and Guard

- **Contents:**
  - Tools: read, edit, write, list, search, shell, fetch, todo.
  - Policy engine.
  - Level 1 sandbox on Windows.
  - Egress proxy.
  - Event log.
  - Approvals in the CLI.
- **Gate:**
  - The CLI agent completes the task suite.
  - The red-team suite passes at Level 1 for everything Level 1 claims.

## Phase 4 · Studio

- **Contents:**
  - In-app Quick profile build with progress and time estimate.
  - Report card.
  - Import and export.
  - Optional Oathburn backend.
- **Gate:** profiles for at least 3 model families, with report cards meeting the quality bar or flagged honestly.

## Phase 5 · Desktop

- **Contents:**
  - Onboarding: the task question, a consent-gated hardware scan, a recommendation, a one-click install and a self-test.
  - Chat with the mode toggle.
  - Models, Studio and Guard screens.
  - The Guard screen is a Burp-style history: filter, detail, allow/deny, and remember per project.
- **Gate:** from a fresh Windows user account to a first useful answer in under 10 minutes, measured on this laptop.

## Phase 6 · Breadth and hardening

- colibri large-model mode.
- Level 2 enforcement as a guided setup.
- macOS sandbox (Seatbelt) and Linux sandbox (bubblewrap with a network namespace).
- Private installer and update channel.
- Full benchmark report.

## Next concrete step

**Spike 1a.** It needs these files:

| Item | Source | Size | Verified by |
|---|---|---|---|
| llama.cpp `b12977` Vulkan x64 | github.com/ggml-org/llama.cpp release | 36.8 MB | GitHub's published SHA-256 |
| llama.cpp source at `b12977`, for headers to build the capture tool | same repository | ~30 MB | git tag |
| Qwen3-4B-Instruct-2507 Q4_K_M | Already on disk in the old folder; its SHA-256 matches Hugging Face (`3605803b…`). Copy it, or re-download from huggingface.co/unsloth | 2.5 GB | SHA-256 |
| Evaluation data: AdvBench (MIT), XSTest (CC-BY-4.0), MBPP (CC-BY-4.0), harmless prompts (license to confirm) | GitHub / Hugging Face | < 5 MB | — |
| Python packages for analysis: numpy, gguf | PyPI via uv, in a project-local environment | ~40 MB | lockfile |

The CUDA build (631 MB with its runtime) is deferred until a speed comparison is worth the disk space.
