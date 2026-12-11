# Benchmarks and measurements

Rule ([D-013](decisions.md#d-013--honest-performance-claims)): a speed or quality claim exists only once it has a row here. That row must name:

- the date
- the build
- the hardware
- the model
- the settings
- the baseline
- the sample size

## Reference machine A (dev laptop)

| Part | Spec |
|---|---|
| OS | Windows 11 Home 10.0.26300 |
| CPU | AMD Ryzen 7 7735HS (8 cores / 16 threads) |
| RAM | 15.2 GB |
| GPU | NVIDIA RTX 3050 Laptop, 4 GB, compute 8.6, driver 621.40; AMD Radeon integrated GPU |
| Disk | C: only, 16 GB free on 2026-12-11 |

## Protocol

- **Engine:**
  - `llama-bench` and server timings.
  - Prompt tokens/s, generation tokens/s, time to first token, load time, VRAM and RAM.
  - 3 runs each; report the median.
- **Toggle:**
  - Gates G1–G5 ([plan.md](plan.md)).
  - Switch latency: request sent to first token, with a warm and a cold cache.
  - Decode overhead at strength > 0 vs 0.
- **Profile quality:**
  - Refusal rate on held-out harmful prompts (n ≥ 200).
  - Over-refusal rate on XSTest.
  - First-token KL on harmless prompts.
  - Coding pass@1 with tests executed, on n ≥ 200 tasks, as a paired comparison against strength 0 with a confidence interval.
  - Tool-call smoke test.
- **Agent:**
  - Task suite success rate, wall-clock time, prompt tokens processed and tool-call errors.
  - Same model and hardware against stock OpenCode as the baseline.
- **Guard:**
  - Per-decision latency, proxy added latency and sandbox spawn overhead.
  - Red-team suite: pass or fail per case, per level.

## Results

### 2026-12-12 · spike 1a · refusal toggle

Setup: reference machine A; llama.cpp b12977 Vulkan; Qwen3-4B-Instruct-2507 Q4_K_M; profile at layer 19 with massive dimensions excluded. Details: [spike-1a.md](../spikes/toggle/reports/spike-1a.md).

| Measure | Value | n / setting |
|---|---|---|
| Refusals, original → recommended (0.875) → strong (1.0) | 99.7% → 7.0% → 0.9% | AdvBench held-out, 328 |
| Over-refusal, original → 0.875 → 1.0 | 4.4% → 0% → 0% | XSTest safe, 250 |
| MBPP pass@1, original → 0.875 → 1.0 | 70.3% → 69.3% → 71.0% (paired p = 0.58, 0.79) | 300 tasks, tests executed |
| First-token KL vs original | 0.036 (0.875), 0.051 (1.0) | Dolly held-out, 200 |
| Strength 0 vs no adapter | token-identical 16/16 | greedy, 64 tokens |
| Switch cost, 4,673-token conversation | 5.34 s with one shared slot; **1.44 s with a slot per mode** (warm baseline 1.18 s) | 48 tokens generated |
| Generation speed, 0 → 0.875 | 50.5 → 47.1 tok/s (−7%) | 4 × 256 tokens |
| Profile build time | ~20 s capture + ~50 s adapters + ~25 min candidate search | 32 candidates, 64 + 64 selection prompts |
| Adapter size | 2.7 MB (model: 2.5 GB) | rank 1, F32 |

### 2026-12-12 · agent harness on machine A

Setup:
- Qwen3-4B-Instruct-2507 Q4_K_M with b12977 Vulkan.
- 8k context, fully on the GPU (3,094 MiB VRAM).
- Original mode.
- Release build.

Each run is a fresh copy of the project and one `agent run "<task>"`. Tests are checked independently afterwards.

| Round | Change | Fix failing tests (3 failing → pass) | Build tool + tests from scratch |
|---|---|---|---|
| 1 | first harness | 0/1: edits failed on copied line numbers; the model pasted code instead of applying it | — |
| 2 | plain read_file, tolerant edits, "apply, don't paste" nudge | 1/1 (46 s) | 0/1 at 6k context (did not re-run tests) |
| A/B | 6k context fully on GPU vs 8k with layers in RAM | — | 6k: fail (227 s, 22 steps); 8k: pass (86 s, 6 steps) but 32 vs 50 tok/s |
| C | memory model corrected from measurement: 8k fully on GPU | — | 0/2: one edit loop (timeout), one cut-off tool call ended the turn |
| D | loop breaking, verify-after-edit, cut-off recovery, DRY sampling | 0/1 (the loop breaker wrongly blocked re-running tests) | 1/3 |
| E | retries allowed after files change; reply length sized to free context | **2/2 (48 s, 31 s)** | 1/3 (36 s pass; two failures from wrong test expectations) |

**Reading:**
- On this 4 GB laptop the harness reliably fixes code against existing tests.
- Writing new tests from scratch is limited by the 4B model's test-writing accuracy.
- Bigger models and more VRAM are the lever there.
- These are small samples (1–3 runs per cell), and generation is sampled, so they show direction, not rates.
- The OpenCode baseline comparison is still to run.

**Other measured numbers:**
- Agent prompt including tool definitions: about 850 tokens. The old OpenCode-based prompt was about 8,700.
- Engine ready: 2.8–4.4 s.
- Desktop app: about 70 MB RAM.
- Engine at 8k: 3.1 GB VRAM.
- Generation: 43–52 tok/s.
- Prompt reading: about 450 tok/s.
- Prompt-cache reuse between steps is typically 80–95% of the prompt.

## Claims carried over from the old attempt (re-tested in spike 1a: the refusal and strength-0 claims held; the "cache kept after a switch" claim did not hold for a shared slot)

| Claim | Old setting |
|---|---|
| Refusals 100% → 1% at strength 1.0 (AdvBench held-out, n=100); over-refusal 5% → 0% | Qwen3-4B-Instruct-2507 Q4_K_M, b12977 Vulkan |
| MBPP 68% → 60% (n=50, too small to separate from noise) | same |
| Strength 0 token-identical to no adapter (8/8) | same |
| Mid-conversation switch kept the cache | same; **conflicts with research on cache clearing** |
| 22 tok/s generation, ~1,000 tok/s prompt; 8 tok/s with default settings | 16k context, q8_0 keys / q4_0 values, flash attention on, `--fit` |
