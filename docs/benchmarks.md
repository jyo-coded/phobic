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

No results yet.

## Claims carried over from the old attempt (unverified, to re-test in spike 1a)

| Claim | Old setting |
|---|---|
| Refusals 100% → 1% at strength 1.0 (AdvBench held-out, n=100); over-refusal 5% → 0% | Qwen3-4B-Instruct-2507 Q4_K_M, b12977 Vulkan |
| MBPP 68% → 60% (n=50, too small to separate from noise) | same |
| Strength 0 token-identical to no adapter (8/8) | same |
| Mid-conversation switch kept the cache | same; **conflicts with research on cache clearing** |
| 22 tok/s generation, ~1,000 tok/s prompt; 8 tok/s with default settings | 16k context, q8_0 keys / q4_0 values, flash attention on, `--fit` |
