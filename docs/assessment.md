# Initial assessment (2026-12-11)

Sources: [`reports/Local coding agent stack.md`](../reports/Local%20coding%20agent%20stack.md) and the five notes files in `research_notes/Local coding agent stack/`. All dates are 2026 unless stated.

## Verdict

**Feasible.** Every pillar has a working open-source precedent. Nobody combines them yet, and that combination is the product.

The hard parts are quality, Windows enforcement and the experience on small machines, not the core mechanics.

| Pillar | Verdict | Key evidence | Main caveat |
|---|---|---|---|
| 1. In-app abliteration | **Feasible** | The method is well established. Heretic itself stores edits as LoRA, with `delta W = -λ·v·(vᵀW)`. heretic-gguf runs the same search directly on quantized GGUF files. | Heretic was **archived on 28 Nov**. Its maintained fork Oathburn is AGPL and still a release candidate. Quality cost varies a lot by model, from about ±1 point to −34 points on coding in outliers. |
| 2. Toggle in ~1 s | **Feasible on stock llama.cpp** | Per-request `"lora":[{"id":0,"scale":s}]`. Scale 0 removes the adapter from the compute graph, so there is no reload. A public precedent ships a rank-1 "uncensored" LoRA beside an unmodified base. | Two traps (detailed under Risks): bug #28674 and the cache being cleared on every scale change. |
| 3. Protection layer | **Feasible, in honest levels** | Codex and Anthropic's sandbox-runtime both enforce on Windows with a dedicated sandbox account plus firewall/WFP rules, after one admin prompt at setup. Microsoft Execution Containers reached GA in October. | Without admin, network control is cooperative only. Windows DNS is an exfiltration channel. Tools using Windows TLS resist inspection. Users approve about 93% of prompts. |
| 4. Hardware onboarding and big models | **Feasible** | Hardware: DXGI + NVML + llama.cpp's device list. Memory and speed estimates: gguf-parser and the HF API. llama.cpp's `--fit` is on by default. colibri (Apache-2.0, native Windows) streams MoE experts from RAM and SSD. | No measured results exist for 4 GB VRAM on Windows. With MoE offload, prompt reading can be about 65 tok/s, so agent prompts must be small and cached. |
| 5. Coding agent | **Feasible, built lean** | pi works with under 1k tokens of prompt; llama.cpp supports native tool calls via `--jinja`. | Small local models' agent skill is the real ceiling. This must be measured, not assumed. |

## Closest existing work

- **Toggle mechanism:**
  - heretic-gguf: search on GGUF files with hot-swapped rank-1 LoRAs. AGPL, Linux only.
  - A published model shipped with an "uncensored" rank-1 LoRA GGUF beside its unmodified base.
  - The old attempt's experiment.
- **Abliteration:** Heretic v2.1.0 (archived) and its fork Oathburn.
- **Agents:** OpenCode, Codex, Goose and pi.
- **Sandboxing:** Claude Code's sandbox-runtime and the Codex Windows sandbox.
- **Hardware fit:** llmfit and gguf-parser.
- **Big models:** colibri.

None of these offers in-app abliteration, a per-task toggle and an enforcing guard in one product.

## Largest risks, ranked

1. **Abliteration may hurt coding quality on some models.**
   - The literature shows usually small losses, with severe outliers.
   - The old run's 68% → 60% on 50 tasks is inconclusive.
   - KL divergence alone is not a reliable quality gate.
   - **Mitigation:**
     - Measure coding and tool use directly, on sample sizes large enough to see a 5-point change.
     - Offer a strength slider.
     - Keep the original model one click away.
     - Show the report card honestly.
2. **The toggle's speed in long conversations.**
   - Builds after the mid-November fixes clear the cache on any scale change, so the reply after a switch re-reads the whole conversation.
   - That is seconds on this laptop, not milliseconds.
   - The old attempt observed the opposite on the same build. Spike 1a settles it.
   - **Mitigation:**
     - Toggle per task by default.
     - One cache slot per mode.
     - RAM prompt cache.
     - Discrete strength steps.
3. **Bug #28674.**
   - The `--lora-init-without-apply` flag still applies the adapter at full strength.
   - An empty `lora` list does not turn it off.
   - **Mitigation:** start at an explicit scale of 0 and send an explicit scale on every request, verified by a gate.
4. **Windows enforcement.**
   - A real network boundary needs a one-time admin setup.
   - Even then:
     - DNS still resolves through a system service.
     - Processes started through WMI escape Job Objects.
     - curl.exe, PowerShell and .NET need the system certificate store for HTTPS inspection.
   - **Mitigation:**
     - Coverage levels shown honestly in the UI.
     - A red-team suite per level.
     - Read-only mode for allowed domains.
     - Few, high-signal approval prompts.
5. **Small models on small hardware.**
   - A 4 GB GPU means 4B-class models fully on the GPU, or offloaded MoE models with slow prompt reading.
   - **Mitigation:**
     - Prompt base of 2k tokens or less.
     - A stable prefix so caching works.
     - A tool-call smoke test per model.
     - Recommendations that set honest expectations.
6. **Upstream churn and licensing.**
   - llama.cpp ships changes daily and has open LoRA bugs.
   - colibri moves fast and has no LoRA support.
   - Heretic is archived and Oathburn is a release candidate; both are AGPL.
   - **Mitigation:**
     - Pin versions, with a gate suite before every upgrade.
     - Keep AGPL tools as optional separate programs.
     - Our own GGUF-native builder is the default.
7. **Dev machine limits.**
   - 16 GB free disk and 4 GB VRAM.
   - Larger-model spikes need about 15 GB more free space.
8. **Scope.** This is a very large product for one owner. Phase gates keep it honest.

## Proven, uncertain, needs a prototype

| Proven (external evidence) | Reported, unverified here | Needs a prototype on our setup |
|---|---|---|
| Abliteration is an exact rank-1 update and can be stored as a LoRA | Refusals 100% → 1% on Qwen3-4B (old attempt) | Gates G1–G5 on `b12977`, including the cache behavior |
| llama-server per-request LoRA scale; scale 0 is free | Cache kept after a mid-conversation switch (conflicts with research) | Heretic/Oathburn LoRA → GGUF equivalence |
| Codex and srt Windows sandbox designs (sandbox account + firewall/WFP) | 22 tok/s at 16k context on this GPU | Level 1 and Level 2 sandboxes against a red-team suite |
| colibri runs GGUF MoE natively on Windows (author's claim, active project) | colibri speeds on laptops | Our lean agent vs OpenCode on the same model |
| Remote GGUF metadata is enough for memory estimates (gguf-parser) | | colibri projection hook; MoE offload speeds on 4 GB |

## On "60× faster"

There is no credible way to promise 60× today. What we can measure and improve:

- **Prompt tokens per task.** The old OpenCode-based prompt was about 8.7k tokens; our target is 2k or less. That cuts prompt reading on every uncached request by about 4×.
- **Cache hit rate.**
- **Switch time:** no reload, versus reloading a second model.
- **Startup time.**
- **Idle RAM.**

Each of these is benchmarked against stock OpenCode on the same model and hardware, and only measured ratios get reported.

## Recommendation

1. Build the lean Rust core described in [architecture.md](architecture.md).
2. Before Phase 2, prove the four risky parts with spikes: toggle, Heretic interop, Windows guard and agent loop.
3. Start with spike 1a, the product's signature feature, which can be tested on this laptop today.
