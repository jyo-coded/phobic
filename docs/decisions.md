# Decision log

Each entry gives the decision, why we made it, the alternatives we rejected, and when to revisit it. Sources for the research facts are in [`reports/Local coding agent stack.md`](../reports/Local%20coding%20agent%20stack.md) and `research_notes/`.

Status values: **Accepted** (we build on it), **Provisional** (we build on it, but a spike decides), **Open**.

---

## D-001 · Start clean; the old attempt is evidence only

- **Date:** 2026-12-11
- **Status:** Accepted
- **Decision:**
  - No code is copied from it.
  - Its measurements are hypotheses to re-test.
  - Its one reusable asset is the Qwen3-4B GGUF file. Its SHA-256 matches the official Hugging Face file, so reusing it is equivalent to downloading it.
- **Why:** The owner does not trust that attempt. It also cut scope the brief requires. (A review of it was kept in this repository until the project became public.)

## D-002 · Own lean core in Rust; do not fork OpenCode or Codex

- **Date:** 2026-12-11
- **Status:** Provisional (spike 1d decides)
- **Decision:**
  - The agent harness, tool executor, policy engine, model gateway and engine supervisor are our own code, in a Rust workspace.
  - We reuse components (llama.cpp, colibri, sandbox and patch code from Codex, a Rust proxy library) rather than whole applications.
- **Why:**
  - **OpenCode:** MIT and excellent, but:
    - Ollama's docs say it needs at least 64k context, while our hardware sweet spot is 8k–32k.
    - It ships about 9 releases a week, so a fork is a permanent merge burden.
    - Its desktop moved to Electron.
    - Its plugin hooks are not documented as an enforcement boundary.
  - **Codex:** Apache-2.0, but it dropped the Chat Completions API (Responses only), and pairing it with llama.cpp is reported as fragile.
  - **Small harnesses work:** pi uses under 1k tokens of prompt and tools, and mini-swe-agent uses bash only. A lean harness is viable for local models.
  - **Our three key features cut across the core:**
    - The toggle touches every request body.
    - The guard touches every tool call and process spawn.
    - Context budgets touch the prompt.
    - Owning the core avoids fighting upstream.
- **Rejected:**
  - A soft fork of OpenCode (the old attempt's path).
  - A fork of Codex.
  - OpenCode plugins only, which leave our UX, prompts and enforcement inside someone else's product.
- **Revisit if:** spike 1d shows our loop clearly underperforms OpenCode on the same local model and tasks, and the gap can't be closed cheaply.

## D-003 · Primary engine: stock llama.cpp `llama-server`, pinned, as a separate process

- **Date:** 2026-12-11
- **Status:** Accepted
- **Decision:**
  - Download official release binaries per backend (CUDA, Vulkan, CPU; ROCm later) and verify each against GitHub's published SHA-256.
  - Pin a build. Phase 1 uses `v1.1.1`, which is build `b12977`.
  - Upgrade only when our gate suite passes on the new build.
- **Why:**
  - It runs almost any GGUF model and supports a per-request LoRA scale.
  - Its `--fit` option auto-places layers, and it supports MoE expert offload.
  - A separate process isolates crashes and keeps upgrades easy.
  - It binds to `127.0.0.1` with a random API key.
- **Rejected:**
  - In-process bindings: a crash takes down the core, and they couple us to the C API.
  - Ollama: no per-request LoRA.
  - vLLM and SGLang: no per-request scale, and Linux only.
  - mistral.rs: no per-request scale. It remains the best fallback engine.

## D-004 · The toggle is a per-request LoRA scale, per task by default

- **Date:** 2026-12-11
- **Status:** Provisional (spike 1a decides the cache strategy)
- **Decision:** Abliteration `W' = (I - r rᵀ)W` is stored as a rank-1 LoRA (`B = -r`, `A = rᵀW`). Low-rank variants such as Heretic's rank-3 norm-preserving form also fit. The protocol:
  - **Launch:** with `--lora-scaled <adapter>:0.0`, never `--lora-init-without-apply`. Issue #28674 (unfixed) leaves that flag at scale 1.0.
  - **Every request:** the gateway always sends an explicit `"lora":[{"id":0,"scale":s}]`. It never sends an empty list (treated as "use the global setting") and never omits the field.
  - **Strength:** offered as a few discrete steps (Original, Recommended, Strong, then Custom in 0.25 steps). Each distinct scale is a separate cache key in llama.cpp.
  - **Default granularity:** per task (session). A mid-conversation switch is allowed, and the UI says it will re-read the conversation.
  - **Under evaluation:** one cache slot per mode (`-np 2` plus slot pinning), and `--cache-ram`.
- **Why:**
  - Scale 0 removes the adapter from the compute graph, so "Original" costs nothing.
  - No reload is needed, and the original model is never modified.
  - The adapter is a few MB, instead of a second copy of the model.
  - There is public precedent: a rank-1 "uncensored" LoRA GGUF shipped beside an unmodified base model.
- **Known conflict to resolve in spike 1a:**
  - The research says builds after the 2026-11-15/17 fixes clear the slot cache on any LoRA change.
  - The old attempt observed the cache being kept on the same build.
  - We measure which is true, and that outputs after a switch equal a fresh run.

## D-005 · A portable "behavior profile"; engine-specific artifacts are derived from it

- **Date:** 2026-12-11
- **Status:** Accepted
- **Decision:** A profile contains:
  - The model's fingerprint: file SHA-256, architecture and dimensions.
  - The refusal direction(s) and layer weights.
  - The target matrices.
  - The recommended and strong strengths.
  - The evaluation report.

  From a profile we derive:
  - A GGUF LoRA for llama.cpp, computed from the dequantized weights of that exact GGUF file.
  - Later, a runtime projection hook for colibri: `out ← out − s·r(rᵀout)` after each attention and FFN/MoE output. That equals orthogonalizing every expert's weights, and it also covers biases.
- **Why:**
  - One format works across engines and quantizations.
  - Directions are tiny and shareable.
  - Adapters must match the exact weights they modify.

## D-006 · Profile builder: our own GGUF-native implementation; Heretic-family tools as an optional external backend

- **Date:** 2026-12-11
- **Status:** Provisional (spikes 1a and 1b decide)
- **Decision:**
  - **Quick (default), on the user's computer:**
    - Capture activations with llama.cpp on the quantized model the user runs, through `llama_get_embeddings_layer_inp`.
    - Compute the difference-of-means direction (Arditi et al., 2024), excluding massive-activation dimensions.
    - Search layers and positions, and later run an optimizer in the style of Heretic, implemented from the published method.
    - Build the adapter, then run the evaluation sweep.
    - All of this is our own permissively licensed code, with no PyTorch and no full-precision download.
  - **Optimized (optional):** Oathburn (the maintained Heretic fork) or Heretic v2.1.0.
    - Runs in an isolated, uv-managed Python environment, installed only when chosen, as a separate process with unmodified code.
    - Uses the Abliteration modifier with `row_normalization` set to `none`/`pre` for an exact rank-1 result, then "Export the LoRA only", then convert to a GGUF LoRA, then check equivalence.
  - **Import:** see D-033.
    - Published adapters or profiles. *(done on 2026-12-14)*
    - A base plus abliterated model pair, by low-rank extraction of the weight difference, with fidelity measured. *(not built)*
- **Why:**
  - Heretic needs full-precision Hugging Face weights and a large GPU: Qwen3-4B takes about 30–40 minutes on an RTX 3090.
  - Heretic was archived on 2026-11-28.
  - Oathburn and heretic-gguf are AGPL; Oathburn is a release candidate from a commercial vendor, and heretic-gguf runs on Linux only.
  - A GGUF-native builder runs on the modest hardware our users actually have.

## D-007 · Enforcement lives in the core tool executor, the OS sandbox and the egress proxy, never in hooks or environment variables

- **Date:** 2026-12-11
- **Status:** Accepted
- **Decision:** Every tool call is checked by the policy engine before it executes, and shell commands run inside an OS sandbox. Network traffic from sandboxed processes can only leave through our proxy, at the levels where the OS can enforce that. Coverage is shown honestly as levels:
  - **Level 1, no admin:**
    - Tool gating.
    - Write restriction to the workspace.
    - A Job Object for the process tree.
    - Proxy variables (cooperative only).
  - **Level 2, one-time admin setup:**
    - A dedicated sandbox account, with firewall/WFP rules blocking all outbound traffic except our proxy. This is the approach used by Codex's elevated mode and srt on Windows.
    - Microsoft Execution Containers (GA 2026-10) is evaluated as a backend.
  - The model's refusal mode never loosens the guard. While an ablation is active, the policy **tightens** by default: more actions ask instead of auto-allowing. No one has measured prompt-injection resistance for abliterated models, so we assume it is worse.
  - The human is asked at connection granularity: first contact with a host, or a new method or path class on a sensitive host such as `git push`. Everything else is decided by policy and logged.
  - Classifiers such as prompt-injection detectors only raise an "ask". They are never the gate.
- **Why:**
  - Codex documents its own hooks as "a guardrail, not a complete enforcement boundary".
  - Proxy variables are cooperative: raw sockets, and Go programs talking to localhost, ignore them.
  - Users approve about 93% of permission prompts, so prompts must be few and meaningful.

## D-008 · Desktop in Tauri 2; CLI with ratatui

- **Date:** 2026-12-11
- **Status:** Provisional (UI framework chosen in Phase 5)
- **Why:**
  - Tauri installers are much smaller than Electron's (about 2.5 MB vs 85 MB in one test).
  - Idle RAM on Windows is similar to Electron, and Electron grows faster with more windows.
  - The Rust backend shares code with the core.
  - ratatui is mature, and Codex uses it.

## D-009 · Hardware discovery

- **Date:** 2026-12-11
- **Status:** Accepted
- **Decision:**
  - **Sources:**
    - DXGI for every GPU and its dedicated memory.
    - NVML for NVIDIA free memory and compute capability.
    - sysinfo for CPU, RAM and CPU features.
    - Free disk space on the models drive.
    - `llama-server --list-devices` as the final check.
  - **Never** use WMI's `AdapterRAM`: it is 32-bit and caps just under 4 GB.
  - Scanning starts only after the user consents, and nothing leaves the machine.

## D-010 · Models larger than VRAM: llama.cpp offload first, colibri after a spike

- **Date:** 2026-12-11
- **Status:** Provisional (spike 1e decides)
- **Decision:**
  - The default is llama.cpp `--fit` plus MoE expert offload (`--n-cpu-moe`), because the toggle works there.
  - colibri (Apache-2.0, native Windows, OpenAI-compatible, tiers MoE experts across VRAM, RAM and SSD) becomes an optional "large model" engine once measured here.
  - The toggle on colibri needs the projection hook from D-005: a patch we would send upstream or keep in a small fork.

## D-011 · Licensing policy

- **Date:** 2026-12-11
- **Status:** Accepted
- **Decision:**
  - No AGPL or FSL code is linked or vendored into our programs.
  - AGPL tools (Heretic, Oathburn, heretic-gguf) are used only as optional, separately installed, unmodified programs.
  - Apache-2.0 and MIT code we vendor keeps its notices, and changed files are marked.
  - The register is in [licensing.md](licensing.md).

## D-012 · No name, no publishing

- **Date:** 2026-12-11
- **Status:** Replaced by [D-037](#d-037--the-name-is-phobic-and-what-keeps-its-old-one) and [D-038](#d-038--open-source-under-apache-20) on 2026-12-14
- **Decision:**
  - We use a local git repository only, with no remote.
  - Code uses neutral placeholder names until the owner chooses one.

## D-013 · Honest performance claims

- **Date:** 2026-12-11
- **Status:** Accepted
- **Decision:**
  - "60× faster" is an aspiration.
  - Every speed claim needs a recorded benchmark in [benchmarks.md](benchmarks.md) against a named baseline, with the same model, same hardware and same tasks.

## D-014 · The Studio is native Rust, with the capture tool as its only helper

- **Date:** 2026-12-12
- **Status:** Accepted
- **Decision:**
  - Profile building runs inside the app with no Python.
  - It uses our GGUF reader (dequantization checked against gguf-py on the dev model's Q4_K and Q6_K weights), our LoRA writer, and a small C++ capture tool linked to the pinned engine's DLLs.
  - The prompts ship with the app: 144 AdvBench prompts (MIT, with attribution) and 144 everyday instructions written for this project (no third-party data).
  - Recommended strength = the smallest strength with ≤ 5% refusals on the selection prompts. This tightens spike 1a's 10%, because the held-out set showed 1.0 had no measurable cost.
- **Why:**
  - It runs on the user's quantized model, on modest hardware, in about 20 minutes on a 4 GB GPU.
  - It reproduced the spike's choice independently (layer 19, "assistant" token).
- **Limits:**
  - Dense models only: MoE down-projections need 3-D adapters.
  - No i-quants.
  - Refusals are judged by phrase markers.

## D-015 · Every process the agent starts, and the engine, runs in a kill-on-close Job Object

- **Date:** 2026-12-12
- **Status:** Accepted
- **Why:**
  - A command's leftover background processes die when it finishes or times out.
  - The engine cannot outlive a crashed app and keep holding GPU memory.
- **Limits:**
  - Not a security boundary: WMI-created processes escape, and there is a tiny window before assignment. Level 2 covers these.

## D-016 · Windows sandbox: own accounts, network filters and a write-restricted token

- **Date:** 2026-12-12
- **Status:** Accepted
- **Decision:**
  - Commands run as one of two dedicated local accounts. Network filters (Windows Filtering Platform, plus a visible firewall rule) cut both off; one may reach programs on this computer when a project allows it.
  - Each command's token may only write where a per-project capability was granted. Folder access is granted to a group, never to the accounts themselves.
  - Each command has its own window station and desktop.
- **Why:**
  - Writing our own small crate (about 1,000 lines) keeps the security-critical part readable and free of other projects' code.
  - File permissions and filters are enforced by Windows, so programs that ignore proxy settings simply can't connect.
- **Lessons:**
  - **Never edit the access list of the interactive desktop** (`WinSta0\Default`). An early version removed its own entry from it, and no new program could start until the next sign-in. The command's own token is restricted instead.
  - Programs look at the folders above a project. PowerShell silently starts in `C:\` when it can't. The sandbox may pass through these folders without listing them, and commands refuse to run anywhere but the project.
  - A filter on Windows' name service (RPC layer) has no effect on local calls, so name lookups stay a known limit.

## D-017 · Linux sandbox: bubblewrap without a network device

- **Date:** 2026-12-12
- **Status:** Accepted
- **Decision:** Commands get their own view of the file system and a network with nothing in it. A helper inside passes connections to the guard's proxy through a socket file.
- **Why:** There is no route to block, so nothing can be forgotten; name lookups and pings are impossible too. bubblewrap is a small, widely packaged program, used unmodified.
- **Lessons from testing it (Ubuntu 24.04 in WSL):**
  - Making `.git/hooks` and `.git/config` read-only is not enough: a command could rename `.git` and put its own in place, whose hooks you would run later. `.git` is now a mount of its own, which can't be moved.
  - File names there are case-sensitive, and a backslash is an ordinary character. The check for "inside the project" now compares exactly on these systems.
  - The lists of protected places had Windows paths only. Browser profiles, keyrings, autostart folders and shell files of Linux and macOS were added, each with a test.

## D-018 · The core lives in the app; no background service

- **Date:** 2026-12-12
- **Status:** Accepted (replaces the service in the first architecture draft)
- **Decision:** Both interfaces use the `hub` directly. They share the history file and the loaded engine.
- **Why:** A service would add an open endpoint, an installer step and a process that is always running. Sharing the engine gives the benefit that mattered.

## D-019 · SQLite for everything that is remembered

- **Date:** 2026-12-12
- **Status:** Accepted
- **Why:** One file, safe against crashes, full-text search built in, public domain. File versions are stored in it compressed, so undo doesn't depend on Git and works in any folder.

## D-020 · Interface: SolidJS and TypeScript in Tauri, types generated from Rust

- **Date:** 2026-12-12
- **Status:** Accepted
- **Why:**
  - Solid updates exactly the text that changed. A streaming reply redraws one block, not the conversation.
  - The whole interface is about 130 KB compressed; pages and the code highlighter load when needed.
  - Generated types make a mismatch between core and interface a build error.
- **Design rule:** the interface is neutral; colour always means something (green verified, blue needs you, red refused or failed, orange refusals off).

## D-021 · "Done" is checked by the app

- **Date:** 2026-12-12
- **Status:** Accepted
- **Decision:** Syntax errors are reported to the model right after writing. If code changed, the project's tests run before the turn ends, and failures go back to the model up to three times.
- **Lesson:** Python recognises outdated compiled files by the second and the file size only. A fix written right after a test run could be tested with the old code, so commands run without writing those files.
- **Rejected after measuring:** a final pass in which the model compares its work with the request. It did not improve the feature task (0 of 6, as before) and took 60% longer.

## D-022 · Expert models: the engine's fitting, not its expert cache

- **Date:** 2026-12-12
- **Status:** Accepted (replaces D-010 for models that fit in RAM)
- **Decision:** Shared weights go to the GPU, with the experts of as many layers as fit; the rest stays in RAM. The refusal switch works in every placement.
- **Why:** At the same GPU memory, whole layers of experts gave 62 tokens/s and the engine's expert cache 51 (granite 1B, machine A).
- **Colibri** and other engines can be connected through their OpenAI-compatible address. The switch needs our engine.

## D-023 · The model is read, not mapped, when it fits on the GPU

- **Date:** 2026-12-12
- **Status:** Accepted
- **Why:** 0.6 GB of RAM instead of 2.7 GB, half a second more to load, the same speed.
- **Also without a GPU,** if the model fits in free memory: the engine keeps its own copy arranged for the processor, so a mapped file is in RAM twice (4.9 GB instead of 3.1 GB for the 4B model). Larger models stay mapped.

## D-024 · The app always ends, and starting it again always opens a window

- **Date:** 2026-12-12
- **Status:** Accepted
- **Why:** Three faults were found by closing the app in every state on an invisible desktop:
  - `taskkill` also closes a hidden window that the window library needs to end the program, so the app stayed around, invisible.
  - Closing while the model was loading took as long as loading.
  - Starting the app again during that time reached the closing one, and nothing opened.
- **Decision:** Closing saves first, doesn't wait for a loading engine (it can't outlive the app), ends the process itself if the normal way fails, and hands a new start over to a new process.

## D-025 · The interface always comes from inside the program

- **Date:** 2026-12-12
- **Status:** Accepted
- **Why:** A plain `cargo build` leaves Tauri in development mode, where the window loads its interface from a development server. That server was running during development, so the app seemed fine; without it, it showed an error page.
- **Decision:** The production mode is fixed in `Cargo.toml`, the server's address is gone from the configuration, and the app doesn't compile without the production mode. The interface is developed in a browser against a simulated core instead.
- **Lesson:** Test what is shipped, with every development tool switched off. Doing that also revealed a race and a weak instruction to the model that development mode had hidden.

## D-026 · The eye is a separate package, and the app only loads the exact file it knows

- **Date:** 2026-12-12
- **Status:** Accepted
- **Why a package:** Not everyone wants a companion, and the app must be complete without one. Installed separately, it costs nothing when it isn't there.
- **Why only exact files:** Its code runs in the app's window, where the guard's questions are answered. Code from anywhere else in there could say yes in your place. The package's SHA-256 is therefore compiled into the app and checked on installing and again before loading. A package for an older version is replaced by the one that came with the app.
- **Consequence:** There is no way yet to load packages made by others. That needs a separate window or frame without access to the app, and is not planned.
- **Not an extension point of the core:** nothing in the core knows about the eye, except its switches in the settings.

## D-027 · The eye shows only what happens, behind the content

- **Date:** 2026-12-12
- **Status:** Accepted
- **Decision:**
  - A working mood needs a working agent. This rule is in one place (`mind.ts`) and tested.
  - It is drawn behind the content. So it can't cover a question, take a click or a focus, whatever goes wrong. (Since D-029 you can take hold of it, but only where nothing else is.)
  - It never replaces an alert. Questions, refusals and errors look and work the same without it.
  - Text is never rewritten for an effect. Light moves over it through the browser's highlights; loose characters are drawn beside the real, already present word, for a tenth of a second.
- **Origin:** The wish was the look of hancore.dev. Its own code and its video carry no licence, so nothing of them is used; the eye, its behaviour and the code were made for this project. The typeface (OFL) and the themes (MIT, by the same author) are used under their licences.

## D-028 · Answers grow in place, without Suspense and endless animations

- **Date:** 2026-12-12
- **Status:** Accepted
- **Why:** Three faults in the interface came to light while the eye was built:
  - Whenever a code block was coloured or a diff loaded, the whole conversation left the page for a moment: the view jumped to the top and the selection was gone. Cause: a `<Suspense>` around the main frame.
  - Lists and code were rebuilt with every token, which also lost the selection.
  - Endless CSS animations had the window drawn 144 times a second, also when it was minimized.
- **Decision:** No Suspense; text grows inside the elements that are already there; one slow clock for everything small that moves; the web view is told when the window is minimized.

## D-029 · The second look: a hunter's eye you can move, 28 themes, one typeface

- **Date:** 2026-12-13
- **Status:** Accepted
- **Moving the eye:** It stays behind the content. The app looks at what is under the pointer: where there is a word, a button or a card, that gets the click; where there is only background, you take hold of the eye. Otherwise an element on top would have had to swallow clicks and scrolling.
- **Where the line to your pointer goes, the iris looks.** Your pointer comes before everything else while it moves; only reading is not interrupted. After three seconds of rest it looks straight at you until the next movement. When the eye looks at you or back at its work, the line grows faint, so the two never disagree. The pupil stays between the lids in every direction, because an eye whose pupil is hidden doesn't seem to look at anything, and a blink passes over it without moving it.
- **Themes carry meaning too:** A terminal theme may have a red that is blue. Allowed, asking, refused and "refusals off" therefore take a colour from the theme only if it has the right hue, and ours otherwise. Every colour that carries text has a contrast of at least 4.5 on every background of its theme. A test holds all 28 to both.
- **Typeface:** Recursive, cut to a form between sans and mono for text and a mono one for code. It has the shapes of a terminal, reads like text, and its zero is an ordinary zero. The sidebar uses it as well, so that the window speaks with one voice.
- **The readout shows only facts:** the place of the pupil, the last bytes received, bytes per tenth of a second, progress of a download. A figure that looks like computing but means nothing was left out on purpose.
- **Reading again never touches the text:** the browser lays colours over it (custom highlights), so a word that is "gone" is transparent and still there to select, copy, search and read aloud. Scrolling only moves it; the line looks its place up again each time.
- **Origin:** the line to the pointer, the figures and the box for themes follow ideas of hancore.dev, the characters in a message box an idea from a chat program. All of it was written here.

## D-030 · Pages are built from cards, and from the app's own controls

- **Date:** 2026-12-13
- **Status:** Accepted
- **Why:** Lists divided by lines, the browser's own drop-down lists and its hover texts made the pages look like documents, and they didn't follow a theme.
- **Decision:** A page is made of parts (`Part`, `Setting` in `parts/controls.tsx`): a name, a sentence, one card. Drop-down lists, sliders, hover texts and resize edges are our own and can be used with the keyboard. Settings have three parts instead of one long page.
- **Found on the way:**
  - Every change of a setting stopped the package and started it again, because the app compared objects instead of the switch itself.
  - A conversation could open a little above its end when the typeface or the message box changed at that moment. Only your own scrolling stops the following now.

## D-031 · The command line is an interface of its own on the same core

- **Date:** 2026-12-13
- **Status:** Accepted
- **What it shares:** everything that does something. `hub`, the settings file, history, guard, proxy, sandbox, Studio and engine are called directly; the 28 themes are read from the desktop package's own file at build time. Nothing of the core was rebuilt for it. Two tests hold it to the desktop app: every setting in `settings.rs` must have an entry in the command line's table, and every command and setting must be in the manual.
- **The conversation belongs to the terminal.** Finished lines are printed once into the normal scrollback, so selecting, copying and searching work as everywhere. Only the lines at the bottom are drawn again, and of those only the ones that changed. A full-screen interface would have looked richer and taken all of that away.
- **Our own drawing instead of a framework:** crossterm for keys and modes, `unicode-width` for widths, and one file (`screen.rs`) that writes. That keeps the program small and its output at zero while nothing happens.
- **Safety in a terminal has its own rules:**
  - All text passes one function that lets no control character through. Otherwise a file or an answer could repaint a question of the guard.
  - A question ignores keys for its first 0.7 seconds, because Enter may have been meant for the prompt.
  - What is cut off in a question is announced, and `Ctrl+O` shows all of it. Line breaks in a command are shown as such.
  - Pasted text never sends itself.
  - Without anybody to ask, the answer is no.
- **It doesn't open just any folder.** A terminal often starts in the personal folder. Working there would hand all of it to the sandbox's account, so that folder, whole drives, system folders and the app's own folder are refused before anything is touched.
- **`abl` says what it is:** directional ablation as in Heretic, done by our own Studio. The old profile is kept, and cancelling leaves nothing behind. For that the capture tool now ends with the build that started it (`studio.rs`), also in the desktop app.
- **The name** is in one file, and the large letters are drawn from it.

## D-032 · The command line and the desktop app are installed separately

- **Date:** 2026-12-13
- **Status:** Accepted
- **Why:** Some people want a window, some a terminal, and neither should have to take the other. They were already separate programs on one core, but there was only a common folder for developers.
- **Decision:** `scripts/package.ps1` makes one complete package for each: the program, the sandbox helper, the Studio's tool, the refusal profiles and the licence texts. One script installs, updates and removes whichever package it lies in. Both use `%LOCALAPPDATA%\PHOBIC`, so installed side by side they share everything without being told.
- **Removing never touches data,** and says where it is. The sandbox's accounts belong to both programs; the installer points them out when the last one goes.
- **Found while packaging,** all of which worked on the development computer and would have failed or embarrassed elsewhere:
  - The command line and the sandbox helper needed the C runtime of Visual Studio, which a fresh Windows doesn't have. It is built in now, as Tauri does it for the desktop app; `scripts/imports.py` checks every package for it. The model engine needs it too, so the installer offers Microsoft's own package.
  - The compiler had written the user name of the development computer into the programs hundreds of times, as paths of source files. Packages are built with neutral paths, and packaging stops if a trace is left.
- **Not done:** signing, and updates that come by themselves. Both need a name and a place to publish first.

## D-033 · A ready-made abliteration file is compared, made anew and tested

- **Date:** 2026-12-14
- **Status:** Accepted
- **Why:** Building a file takes minutes on a small model and much longer on a big one, and others publish theirs. But such a file doesn't say which model it was made for: those we looked at name only the architecture. One for another model of the same shape loads without an error and then does nothing, or damage. And a LoRA can be trained to do anything.
- **Decision:**
  - **The weights decide, not names.** An abliteration is computed from the model's weights, so these must explain it. For the right model they explain over 90%, with every recipe, strength and compression we tried; for other weights of the same shape 0.2% at most ([benchmarks](benchmarks.md)). Below 50% the file is refused.
  - **Only the directions are used.** The rest is computed again from the copy of the model at hand. The file then fits this copy, also if it is compressed differently, and a change that was trained into it doesn't get through. What remains is the choice of the directions; the test is there for that.
  - **A test on this computer has the last word.** Refusals must drop to 20% or less, everyday answers may drift by at most 1 nat, and they must still be language. The strength its maker meant comes first; a stronger one is only used if that isn't enough.
- **Considered:** trusting the name of the repository (a fine-tune often calls itself a compressed copy of the original); refusing only what the engine refuses (it looks at sizes only); accepting whatever passes the test (a small trained change could hide in it).
- **Left out:** files for PyTorch (`.safetensors`), and methods that optimise the weights freely. Their change doesn't come from the model's own weights, so it can't be told apart from training.
- **The name:** "refusal profile" became **abliteration file**. The owner's first reaction to "add-on" was that it says the opposite of what the file does.

## D-034 · A model without refusals gets a label instead of a switch

- **Date:** 2026-12-14
- **Status:** Accepted
- **Why:** For a downloaded "abliterated" model the app showed "Refusals on: the model as its makers released it", and the stricter rules of "refusals off" stayed off, because only the app's own switch was looked at. Both were wrong.
- **Decision:**
  - No switch, the label *Refusals removed*, and the way to the original. The guard is as strict as with refusals switched off.
  - **"Removed" is only said if the author says it.** A test can't tell why a model doesn't refuse: the original Qwen3 0.6B declined 2 to 3 of our 48 questions. By a test alone the label is *Hardly refuses*, and *Refusals partly removed* if an altered model still declines more than 20%.
  - The measured share is kept with the model. The models of our own list are known by their fingerprint and never marked.
- **Found on the way:** The Studio judged the first 48 tokens of an answer. A model that thinks first hasn't answered by then, and always begins with the same tag, so it seemed to refuse nothing and to drift nowhere. It is now told to answer at once where its template allows that, and the result is checked once more with thinking. Gemma 3 1B needs more than 48 tokens to get to its refusal (28 of 48 found, 36 with 200 tokens): the numbers that count use 80 now.

## D-035 · Conversations are put into a form the model's template accepts, right before they are sent

- **Date:** 2026-12-14
- **Status:** Accepted
- **Why:** The first real session with Qwen3.5 0.8B ended for good. The model repeated whole functions inside a tool call until it was cut off; the call stayed in the conversation, and from then on the engine refused every request ("Failed to parse tool call arguments"). 73 of the 81 templates we tried do that. Others refuse what the agent sends in ordinary use: after "stop" and a new message there are two messages of yours in a row, which Mistral's templates don't accept. A conversation that breaks such a rule once breaks it in every later request.
- **Decision:**
  - The engine is asked once, when it has started, what the template minds (`manners.rs`; five small questions without generating anything). Every conversation then passes one place that changes only what this template needs. Models without such rules get what they always got.
  - What is saved stays as it was. Sessions that were dead can be continued, and another model can go on with a session that contains tool calls.
  - A model whose template never mentions tools says so in the session: it can only talk, also if it claims otherwise.
- **With it:** the check for endless repetition now also notices long pieces (from 61 to 1,500 characters, six times and at least 4,000 characters) and repetition while thinking; a call that was cut off is named as such to the model; a model that stops without a word is asked once for an answer; messages of the engine are one line.
- **Considered:** asking every template for its source text and guessing (there are too many ways to write the same rule); changing the saved conversation (it would have to be changed back for the next model).
- **Open:** models without tools could be given them as text. Other engines than llama.cpp can't be asked, so nothing but broken calls is changed for them.

## D-036 · A command runs unasked only if all of it is understood and only reads

- **Date:** 2026-12-14
- **Status:** Accepted
- **Why:** The rules looked at the first word of a command. `echo`, `type`, `new-item` and `git commit` counted as harmless, whatever followed. Of 61 commands made to change something, 59 got through in *Plan only* and *Ask first*, and 54 of them really changed files when run: by `>`, through a pipe (`ls | Remove-Item`), in `$(…)` and script blocks, with Git, or as a program in the project that is called `ls`.
- **Decision:**
  - `effects.rs` reads the line as PowerShell or sh does. Only if every part is known and only reads does it run unasked. Anything else is a change: refused in *Plan only*, asked about in *Ask first*.
  - Where a command writes is judged like the path of a file tool, also after `cd`: Git's own files, the app's folder and system places are refused in every mode. Outside the project it asks, unless the sandbox stops it anyway.
  - "Allow all edits in this session" covers commands that only write inside the project, and nothing more.
- **How it is tested:** `tests/unasked.rs` doesn't trust our reading. Everything the guard lets through is really run in a folder of its own, which is compared before and after. 37 everyday commands have to stay free of questions.
- **The price:** in *Plan only* and *Ask first* some harmless but unusual commands are held, and `git add`, `git commit` and `mkdir` as well. Without the sandbox, also *Work freely* asks when it can't tell what a command does.
- **Considered:** a rule for `>` alone (it leaves pipes, `$(…)`, Git and programs with a harmless name open); comparing the project after each command and undoing changes (too late for *Plan only*).
- **Open:** what such commands read outside the project is not asked about.

## D-037 · The name is PHOBIC, and what keeps its old one

- **Date:** 2026-12-14
- **Status:** Accepted (the owner's decision)
- **Decision:** The product is called **PHOBIC**, and `phobic` where small letters are usual: the command, the programs, the crates, the repository. The name is not an abbreviation.
- **What goes on working,** so that nobody loses anything:
  - Data in `%LOCALAPPDATA%\LocalCodingAgent` (`~/.local/share/local-coding-agent`) is used where it is, as long as there is none under the new name. It is not moved: it can be many gigabytes, and an older version may still use it.
  - Variables `AGENT_…` and a file `agent.home` count if there is no `PHOBIC_…` and no `phobic.home`.
  - The installer replaces an older installation, keeps the place of its data, and leaves a command `agent` that starts the new program.
  - What the desktop window remembers is copied once to the folder of the new identifier (`dev.phobic.desktop`).
- **What keeps its old name:** the sandbox's Windows accounts and group (`AgentSandbox…`), its firewall rule, the text that capability SIDs are made from, and the variable of the self-test. They were written into Windows and into folder permissions when the sandbox was set up. With other names that setup would be void without a word, and an administrator would have to repeat it.
- **Left alone:** the research notes, which are older than the name.

## D-038 · Open source under Apache-2.0

- **Date:** 2026-12-14
- **Status:** Accepted
- **Why:** The owner wants the project to be public and open source.
- **Decision:** Our own code is under the **Apache License 2.0**. It fits everything that is linked in (MIT, BSD, ISC, Zlib, Apache-2.0, unchanged MPL-2.0), includes a grant of patents, and says clearly that it doesn't give away the name. The project may still be sold, by the owner and by others.
- **Considered:** MIT (shorter, but silent about patents and the name); GPL or AGPL (would force products built on it to be open, and D-011 wants to keep that choice free).
- **Not in the repository:** the engine, models, test data, builds, everything in `.dev`, and personal data. The whole history was searched for keys, addresses and names before it was published.

## D-039 · In the terminal, the eye is a picture where the terminal can show one

- **Date:** 2026-12-14
- **Status:** Accepted
- **Why:** A terminal's characters are a hundred times as large as those the desktop eye is made of, so the eye looked blocky there. The owner wanted small characters.
- **Decision:**
  - The painter of the desktop eye was written again in Rust (`fine.rs`), with the same shapes, light and colours. It draws with a cut-out of the same font, which is part of the program: nothing to download, nothing to install.
  - The picture is sent as **Sixel**, an old and open format that Windows Terminal shows since version 1.22. The terminal is asked at the start whether it can, and how large a character is. Places as dark as the background stay open, so a transparent window stays transparent.
  - It hangs in lines that leave room for it. Text beside it is written without touching it, and it is only sent when it changes: nothing at rest, about 20 times a second while it moves and 10 times beside an answer. Measured in the engine of Windows Terminal 1.25: 2.4 ms to paint, 6% of one core while the model writes (3% with the eye made of text), nothing at rest.
  - Elsewhere the eye is made of text as before, but its lids are now fine lines of Braille dots instead of half blocks.
- **Considered:** smaller text (a terminal has one size); only Braille or blocks (finer, but no letters, and those are what the eye is); Kitty's protocol (not in Windows Terminal).
- **Open:** terminals on Linux and macOS that could show it aren't asked yet, because reading their answer is different there and was not tested.
