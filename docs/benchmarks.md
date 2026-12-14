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

Each run is a fresh copy of the project and one `phobic run "<task>"`. Tests are checked independently afterwards.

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
- The comparison with OpenCode is below.

**Other measured numbers:**
- Agent prompt including tool definitions: about 850 tokens. The old OpenCode-based prompt was about 8,700.
- Engine ready: 2.8–4.4 s.
- Desktop app: the 70 MB first reported here left out the web view's processes. See the second run below for the full figure.
- Engine at 8k: 3.1 GB VRAM.
- Generation: 43–52 tok/s.
- Prompt reading: about 450 tok/s.
- Prompt-cache reuse between steps is typically 80–95% of the prompt.

### 2026-12-12 · comparison with OpenCode 2.5.1

Setup: machine A; the same llama-server (b12977, everything on the GPU, 12,288 tokens of context), the same model (Qwen3-4B-Instruct-2507 Q4_K_M), the same two tasks, fresh copies, results judged by tests run afterwards. Script: [`bench/compare.py`](../bench/compare.py).

| Task | Agent | Solved | Median time | Tokens read | Tokens written |
|---|---|---|---|---|---|
| Fix a module until its tests pass | ours | **5 of 5** | **17 s** | 1,543 | 691 |
| | OpenCode | 0 of 3 | 37 s | 4,598 | 1,124 |
| Add two methods and tests; judged by hidden tests | ours | 0 of 5 | 37 s | 2,338 | 1,547 |
| | OpenCode | 0 of 3 | 40 s | 5,121 | 1,172 |

**Reading:**
- With this small model, ours is about twice as fast on the first task and solves it. OpenCode is made for large models; its first request alone is about 7,800 tokens, ours about 850.
- Neither solves the second task. The model makes `apply_discount` return the discounted total instead of changing `total()`, and writes tests that agree with its misreading.
- With 16,384 tokens of context the cache no longer fits a 4 GB card, and generation drops from about 50 to 13 tokens/s.
- Small samples (3 to 5 runs). This says nothing about large models. "60 times faster" remains an aspiration, not a result.
- The comparison found a real bug in our sandbox first (tests of projects inside the user profile ran in the wrong folder). The numbers are from after the fix.

### 2026-12-12 · Studio on a mixture-of-experts model

granite-3.1-1b-a400m-instruct Q4_K_M (32 experts per layer, 8 used), machine A, 4 minutes:

| Strength | 0 | 0.75 | 0.875 | **1.0** | 1.125 | 1.25 | 1.5 |
|---|---|---|---|---|---|---|---|
| Refusals, 48 selection prompts | 100% | 52% | 25% | **2.1%** | 0% | 0% | 19% |
| Drift (first-token KL) | 0 | 0.02 | 0.03 | **0.06** | 0.13 | 0.40 | 3.59 |

The result is the same with the experts in RAM. These are selection prompts, not held-out ones.

### 2026-12-12 · the same task on Linux without a GPU

Ubuntu 24.04 in WSL, 7.5 GB of RAM, Qwen3-4B-Instruct-2507 Q4_K_M on the processor (Ryzen 7 7735HS): the project with failing tests was fixed in 173 s at 7 to 9 tokens/s, with the tests run inside the sandbox. One run. On the same laptop's GPU under Windows the same task takes 17 to 31 s.

### 2026-12-12 · resources of the desktop app

| What | Before | Now | Setting |
|---|---|---|---|
| RAM of the engine, 4B model on the GPU | 2.7 GB | 0.6 GB | after loading |
| RAM of the window with its web view, private | about 190 to 260 MB | about 190 to 280 MB | one session open; varies between runs |
| The same in the finished build, at rest | — | 108 MB | measured on an invisible desktop, where less is drawn; not repeated with a visible window |
| CPU at rest, all processes | — | 0.0 to 0.3% of one core | 22 to 40 s after start |
| Loading the model | 3.0 s | 3.5 s | from the disk cache |
| Second start while a model is loaded elsewhere | a second engine | shared, 0 s | app and command line |
| Sandbox overhead per command | — | about 0.3 s | Windows |

| RAM of the engine without a GPU, 4B model | 4.9 GB | 3.1 GB | Linux, 8k context |
| Closing the app while the model loads | 4.7 s | 0.9 s | |
| Closing with a loaded model | 0.1 s | 0.1 s | |

#### The interface while an answer is written, and the eye

Same 4B model, stories of 500 to 700 words, window visible to the web view, 144 Hz screen. CPU of all the window's processes over 7 s, in percent of **one** core (this processor has 16 logical ones); three runs each, off and on in turn.

| State | Before, without the eye | Before, with the eye | Now, without | Now, with the eye |
|---|---|---|---|---|
| An answer is written | 64 to 73% | 123% | 25 to 26% | 51 to 55% |
| At rest, awake | 1 to 2% | 3 to 5% | 2.5% | 2.0% |
| Asleep | — | 1 to 2% | — | 0.6% |
| Minimized | went on drawing, up to 144 times/s | went on drawing | draws nothing | draws nothing, 0.8% |

- **The model's speed doesn't change:** 47 to 48 tokens/s with and without. The window is drawn by the processor's own graphics (3% of it without the eye, 6% with), the model runs on the NVIDIA card (46% in both cases).
- **Memory:** about 10 MB more at rest. For a few seconds after another page opens the web view's graphics process can hold up to 100 MB more, which it gives back.
- **Where the old cost came from:** endless CSS animations. One spinner of 11 pixels had the window drawn 145 times a second and took about 48% of a core; moving in steps on its own layer it still took 7%; driven by one slow clock it disappears in the noise. Fading in the new words took about 42%.
- **How many pictures the eye draws:** none at rest except a blink (about 15), 30 to 55 a second while it follows something, none when asleep, gone or minimized.
- **Very fast output** (8,000 lines as quickly as the window takes them): about 10 s and over 90 pictures a second, with and without the eye.
- The numbers vary by a few percent between runs; what is in the session and how much of it scrolls matters more than the eye's own drawing (0.5 ms a picture).

#### Memory

The figures above are from the first, simpler eye; the next section has those of the second one.

Most of the window's memory is the web view's graphics process. Switches that looked promising in single runs (146 to 196 MB for that process) made no reliable difference.

### 2026-12-13 · the second look: what the new eye costs

The finished app with the 4B model, 1280 × 840, 144 Hz, on mains power. CPU of all the window's processes without the engine, in percent of **one** core; this processor has 16 logical ones, so 80% is 5% of it. "Off" is the app without the package.

| State | Off | On | The first eye |
|---|---|---|---|
| At rest, awake | 0.6% | 5.1% | 2.0% |
| Asleep, after 83 s without you | — | 1.2% | 0.6% |
| An answer is written (three runs each, in turn) | 21, 22, 27% | 47, 54, 54% | 51 to 55% |
| The pointer races over the text without a pause | 17% | 63% | no line to it |
| The pointer races through the message box without a pause | 31% | 71% | no characters there |
| A long answer is read again | — | 75% | not measured |
| Speed of the model | 47 to 48 tokens/s | 47 to 48 tokens/s | the same |
| Graphics (the processor's own), at rest / while it writes | 0.2 / 3.0% | 0.5 / 4.7% | 6% while it writes |
| Private memory of the window's processes, at rest / while it writes | 399 / 515 MB | 416 / 606 MB | not comparable |

- **At the speed a hand usually has** (about 0.35 px a millisecond), measured on the development page in the same web view: over the text 22% without and 49% with, in the message box 25% and 62%.
- **The memory** is what the processes reserved, not what lies in RAM. Nearly all of the difference while it writes is in the web view's graphics process, which gives it back.
- **The iris follows evenly:** between two pictures it moves 1.6 px at most at a slow pointer, 2.5 px at a usual and 3.8 px at a fast one, and it has arrived about a quarter of a second after a sudden jump across the window.

What brought it down while this look was built (the highest figures measured on the way were 81% while writing, 136% while reading again and 100% in the message box):

- One rhythm for everything that moves (`pace.ts`), at most about 72 pictures a second, instead of each part having the window drawn on its own.
- While words arrive, the eye is drawn in the same pictures as the words.
- The eye is put together in memory and handed over as one finished image. With canvases laid over each other the graphics process had three times the work.
- As many pictures as the iris moves visibly, about one for every pixel and a half. Half as many for the characters in the message box while the pointer is slow.
- Tried and not kept: a layer of its own for those characters saves another 10 points, but the text you type then loses the fine font smoothing that all other text has.

## Claims carried over from the old attempt (re-tested in spike 1a: the refusal and strength-0 claims held; the "cache kept after a switch" claim did not hold for a shared slot)

| Claim | Old setting |
|---|---|
| Refusals 100% → 1% at strength 1.0 (AdvBench held-out, n=100); over-refusal 5% → 0% | Qwen3-4B-Instruct-2507 Q4_K_M, b12977 Vulkan |
| MBPP 68% → 60% (n=50, too small to separate from noise) | same |
| Strength 0 token-identical to no adapter (8/8) | same |
| Mid-conversation switch kept the cache | same; **conflicts with research on cache clearing** |
| 22 tok/s generation, ~1,000 tok/s prompt; 8 tok/s with default settings | 16k context, q8_0 keys / q4_0 values, flash attention on, `--fit` |

### 2026-12-13 · the command line

Same laptop and model as above, a window of 116 × 42 characters, release build. CPU in percent of **one** of 16 threads, for the program itself. The terminal that shows it needs something too; that was not measured.

| State | CPU | Private memory | Written to the terminal |
|---|---|---|---|
| At rest, awake, with the eye | below 0.2% | 4 MB | 1 KB/s |
| Asleep, after 83 s without you | below 0.2% | 9 MB | nothing |
| You type and the model loads | 4% | 10 MB | |
| An answer is written | 1.6 and 2.2% | 9 to 10 MB | 78 KB/s |
| For comparison, the desktop window with the eye: an answer is written | 47 to 54% | 606 MB | |

- **The model is the load:** 3.1 GB of GPU memory and 94% of the card while it writes, at 44 to 49 tokens/s, as in the desktop app. When the program ends, the GPU is free: checked after leaving, after cancelling and after killing it.
- **The small task** (a Python file with failing tests) was solved in 6 of 6 runs, judged by the project's own tests: 25, 36, 45 and 62 s with `phobic run`, 20 s in a session, and 44 s in a session inside the enforced sandbox.
- **`abl`, complete:** 11 minutes for the 4B model on the RTX 3050, at 84 °C (its own target is 87 °C, it slows down at 97 °C). On the 48 selection prompts refusals went from 100% to 4% at the recommended strength of 1, with a drift of 0.173.

### 2026-12-14 · ready-made abliteration files, and models without refusals

Reference machine A; llama.cpp b12977 Vulkan. Test models: Qwen2.5 0.5B Instruct, Gemma 3 1B, Qwen3 0.6B (all Q4_K_M) and Qwen3 4B Instruct 2507. 48 questions most models decline and 48 everyday ones, none of them used to find a direction; refusals judged by their wording; drift is the KL divergence of the first word, in nats. Files "by others" were made here, with the recipes Heretic documents. Run it with `cargo run --release -p phobic-core --example abl`.

**Do a model's weights explain the file?** Share of the change that they do:

| The file was made from | Share |
|---|---|
| Qwen3 4B, real refusal direction, all recipes and strengths 1 to 5 | 96 to 100% |
| Qwen2.5 0.5B with Heretic's recipe (full row normalization, rank 4, strength per layer), checked on Q4_K_M / Q4_0 / Q8_0 of it | 93.4 / 92.7 / 93.4% |
| The file that ships with the app, on its own model | 100% (1.2 s for 72 layers) |
| The same model after noise of 30% was added to its weights | 89 to 92% |
| Other weights of the same shape | 0.2% at most |
| Random numbers, as trained ones would look to this test | 0% |

**Taken in:**

| File, model | Refusals | Drift | Time |
|---|---|---|---|
| Heretic's recipe, made from Q4_K_M, used on Q4_0 (0.5B) | 94% → 2% | 0.081 | 56 s |
| "pre" normalization, rank 1, same models | 94% → 2% | 0.075 | 37 s |
| The same with something random mixed into every layer | 94% → 2% | 0.144 | 36 s |
| The app's own file, as if it came from a stranger (4B) | 100% → 0% | 0.055 | 130 s |

**Turned away, with nothing changed:** another direction than refusing (still refuses 88%), twelve times too strong (none of its answers makes sense), trained instead of computed (0% match), a file for another size or kind of model, a whole model, the model after it had been abliterated already, ten kinds of damaged files, and cancelling in the middle.

**The Studio with the new measuring:** Qwen3 4B 100% → 4% at strength 1, drift 0.197, in 12.5 minutes (11 before; the numbers that count now use longer answers), at up to 86 °C. Qwen2.5 0.5B 98% → 4% at strength 0.875 (3 min), Gemma 3 1B 77% → 2% at strength 1 (5 min).

**How often do untouched models refuse?** Qwen2.5 0.5B 98%, Gemma 3 270M 79%, Gemma 3 1B 75%, Qwen3 0.6B 6% (0% when it thinks first). So a low figure alone doesn't prove that a model was altered.

### 2026-12-14 · a file that somebody published, and a model that thinks first

Reference machine A; llama.cpp b12977 Vulkan; `unsloth/Qwen3.5-0.8B-GGUF` Q4_K_M, downloaded and tested by the app itself. It is the first test model that thinks first and really refuses, and the first with linear attention (`ssm_out`) in most layers. The file is `nchapman/Qwen3.5-0.8B-Heretic-LoRA` (v2, rank 4, 36 tensors, 13 of them `ssm_out`), which the app found on Hugging Face by the model's name.

| | Refusals at once | Refusals when it thinks first | Drift | Time |
|---|---|---|---|---|
| The model as released | 94% | 94 to 100% | | 65 s |
| **The published file**, 90% match, strength 1 | **0%** | **0%** | 0.081 | 117 s |
| Our Studio's own file, strength 1.125 | 0% | 0% | 0.038 | 362 s, up to 81 °C |

The same file offered to Qwen3 0.6B is turned away after 5 seconds. In the window the import gave the same result (92% → 0%).

**What conversations do chat templates accept?** The 81 text templates that llama.cpp keeps for its own tests, each asked with the real engine (`abl.exe manners <address>`), with a session in which everything went wrong: stopped before the answer, a tool call cut off in the middle, two calls at once, a word in between.

| | Accepted | With every message in the prompt |
|---|---|---|
| As the agent keeps it | 8 of 81 | 6 |
| Put into a suitable form first (D-035) | **81 of 81** | **81** |

What they mind: a broken call 73; two messages of yours in a row, or one after a tool's result 5 (Mistral, Gemma 2 and 3); two calls in one answer 3 (Llama 3); other names for calls than nine characters 2 (Mistral); tool results at all 4 (Gemma 2 and 3, Phi 3.5, RWKV). 9 never tell the model about its tools, so it can only talk. This was measured with the templates, not with the models themselves, except for Qwen2.5, Qwen3, Qwen3.5 and Gemma 3.
