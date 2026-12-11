# Runtime adapter (LoRA) switching and activation steering in local LLM inference engines — state as of 2026-12-11

*Method note: llama.cpp facts were checked directly against `ggml-org/llama.cpp` master source files and the GitHub API (issues, PRs, tags, releases) on 2026-12-11. "Master" means the default branch as fetched that day. Other engines were checked against their current official docs or source on the default branch. Dates on issues and PRs are creation or merge dates as reported by GitHub.*

---

## 1. llama.cpp llama-server: LoRA flags, per-request `lora` field, `/lora-adapters`, batching, issue #28674, quantized bases and backends, overhead, KV and prompt-cache behaviour

### Takeaway
llama-server can switch a LoRA's scale per request with no model reload. The request shape is `"lora":[{"id":0,"scale":s}]`. Adapters you leave out of the list get scale 0. A scale-0 adapter is removed from the compute graph entirely. The LoRA runs as a separate low-rank matmul on top of the quantized base weights.

Three caveats matter for the design:
- **Both documented "zero" states are broken on master.** `--lora-init-without-apply` still leaves scale at 1.0, and `"lora": []` is treated exactly like an omitted field, which means "use the global config". Issue #28674 is real; it was auto-closed as stale, and its fix PR #28707 is still unmerged.
- **Any change in LoRA config throws away the slot's KV/prompt cache.** Since the November 2026 fixes, the next request re-processes the whole prompt. This is correct, but it means the toggle costs a re-prefill, not a reload.
- **Requests with different LoRA configs are never batched together.**

### Cited Findings
**CLI flags (master)**
- `--lora FNAME` loads an adapter; use comma-separated values for several. Each `--lora` entry is pushed with scale `1.0`. The flag is defined for both the common examples and `export-lora`. — [arg.cpp](https://github.com/ggml-org/llama.cpp/blob/master/common/arg.cpp), [server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)
- `--lora-scaled FNAME:SCALE,...` loads adapters with user-defined scales. A malformed value throws `lora-scaled format: FNAME:SCALE`. — [arg.cpp](https://github.com/ggml-org/llama.cpp/blob/master/common/arg.cpp)
- `--lora-init-without-apply` is server-only. Its help text says it loads adapters without applying them, to be applied later via `POST /lora-adapters` (default disabled). Its handler only sets `params.lora_init_without_apply = true`. — [arg.cpp](https://github.com/ggml-org/llama.cpp/blob/master/common/arg.cpp)
- In `common.cpp`, the flag only skips the initial `common_set_adapter_lora(lctx, params.lora_adapters)` on the context. Nothing in `tools/server/*.cpp` references `lora_init_without_apply`, so the server's global adapter list keeps scale 1.0. — [common.cpp](https://github.com/ggml-org/llama.cpp/blob/master/common/common.cpp), [server-context.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-context.cpp)

**Per-request `lora` field**
- The README documents `lora` as an option of `POST /completion`:
  - It is a list of objects with `id` and `scale`, for example `[{"id": 0, "scale": 0.5}, {"id": 1, "scale": 1.1}]`.
  - Adapters not listed default to scale `0.0`.
  - Requests with different LoRA configs are not batched together, which may degrade performance.

  — [server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)
- The README says `/v1/completions` and `/v1/chat/completions` also support llama.cpp `/completion`-specific features. It does not list `lora` explicitly under those endpoints. — [server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)
- Parsing is done by `parse_lora_request()`. Each entry reads `id` (default `-1`) and `scale` (default `0.0`) into a `std::map<int,float>`. — [server-common.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-common.cpp)
- `get_task_lora()` returns `task.params.lora.empty() ? params_base.lora_adapters : construct_lora_list(task.params.lora)`, with the code comment "per-request lora if given, otherwise the global config". So an empty list `[]` behaves exactly like an omitted field. — [server-context.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-context.cpp)
- `construct_lora_list()` copies the global adapter list and sets each adapter to the requested scale, or `0.0` if it is not listed. IDs outside `[0, n_adapters)` are silently never matched in this function. — [server-context.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-context.cpp)

**`/lora-adapters` endpoints**
- `GET /lora-adapters` returns `[{"id":0,"path":"...","scale":0.0}, ...]`. The README says adapters load at scale 1 by default and that `--lora-init-without-apply` initializes them at 0, which the code contradicts (see the #28674 findings below). The README also says the per-request `lora` field overrides this value. — [server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)
- On master the GET response also includes `task_name`, `prompt_prefix`, and for aLoRA adapters `alora_invocation_string`/`alora_invocation_tokens`. — [server-task.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-task.cpp)
- `POST /lora-adapters` takes a body like `[{"id": 0, "scale": 0.2}, {"id": 1, "scale": 0.8}]` and sets the global scales. Per-request `lora` overrides it. To disable an adapter, remove it from the list or set its scale to 0. — [server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)

**Batching**
- The slot batch-compatibility check returns true only if, among other conditions, `are_lora_equal(lora, other_slot.lora)` holds. — [server-context.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-context.cpp)
- `are_lora_equal()` compares list size, then each entry's `scale` and adapter pointer. Any scale difference, including fractional ones, therefore counts as a different config. — [server-common.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-common.cpp)

**Issue #28674: verified to exist, unfixed**
- Title: "Misc. bug: server: --lora-init-without-apply leaves adapters at scale 1.0, and per-request "lora": [] does not zero unlisted adapters". — [#28674](https://github.com/ggml-org/llama.cpp/issues/28674)
  - Opened 2026-09-09 and closed 2026-10-25 by the github-actions bot as stale (`not_planned`), not fixed.
  - Tested on v0.4.0 (commit 5266f24) and b10088 with a CUDA RTX 3090, Qwen3.6-27B Q4_K_M, and two f16 rank-16 LoRAs.
- Reporter's measurements: 47 fixed prompts at temperature 0, compared item by item against a no-adapter server. — [#28674](https://github.com/ggml-org/llama.cpp/issues/28674)
  - `GET /lora-adapters` showed scale 1.0 immediately after load with `--lora-init-without-apply`.
  - `"lora": []` produced output byte-identical to sending no field: 16 items differed from baseline.
  - Launching with `--lora-scaled A:0.0,B:0.0` reproduced the no-adapter baseline exactly: 0 differing items over 2 repeats.
  - After `POST /lora-adapters` set both adapters to 0, 6 items still differed with default prompt caching and 0 differed with `cache_prompt:false`. The reporter attributed the residue to prompt-cache reuse (#26207).
- Fix PR #28707, "server : honor --lora-init-without-apply and empty lora lists", is open and unmerged as of 2026-12-11. — [PR #28707](https://github.com/ggml-org/llama.cpp/pull/28707)
  - It makes the flag store scale 0 and makes an explicit `[]` zero every adapter.
  - Its author asked ngxson and danbev for review. A CI failure was attributed to an unrelated FP16 `ADD_ADD` tolerance problem.
- The master code fetched 2026-12-11 still shows both behaviours (see `get_task_lora` and the flag handler above). — [server-context.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-context.cpp), [arg.cpp](https://github.com/ggml-org/llama.cpp/blob/master/common/arg.cpp)

**KV and prompt-cache reuse across LoRA changes**
- #26207, reproduced on b10121 server-cuda: cached prompt KV was reused across requests that selected *different* per-request adapters, silently contaminating output with the previous adapter. The workaround was `cache_prompt:false`. It was closed as stale on 2026-10-25. — [#26207](https://github.com/ggml-org/llama.cpp/issues/26207)
- #30366 reported that slot KV was reused after the *global* LoRA config changed. It was fixed by PR #30367, "server : clear slot cache when the global lora config changes", merged 2026-11-15 (commit 58a4a6b). — [PR #30367](https://github.com/ggml-org/llama.cpp/pull/30367), [#30366](https://github.com/ggml-org/llama.cpp/issues/30366)
- PR #32434, "server: slot_sched: fix lora and recurrent", was merged 2026-11-17 (commit 52975342 is dated 2026-11-18). — [PR #32434](https://github.com/ggml-org/llama.cpp/pull/32434)
- An alternative, PR #30275 "server: track LoRA settings per prompt cache entry", was closed without merge. — [PR #30275](https://github.com/ggml-org/llama.cpp/pull/30275)
- Master behaviour in `launch_slot_with_task`:
  - The task's LoRA config is compared with the LoRA config that the slot's KV state was *built with*. A code comment notes that the state can come from the prompt cache.
  - If the configs differ and `lora_should_clear_cache()` is true, the code calls `slot.prompt.clear()`.
  - Only aLoRA ("activated LoRA") switches keep the cache, and only when the current config has no enabled adapters or only aLoRAs and the next config is all aLoRA.

  — [server-context.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-context.cpp), [server-common.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-common.cpp)
- The host-RAM prompt cache (`server_prompt_cache`) stores the LoRA config with each cached state. Its lookup skips states built with a different config ("skipping, other lora config"). The slot scheduler also skips slots whose state would be cleared by the new config. — [server-slot-sched.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-slot-sched.cpp)
- `-cram, --cache-ram N` sets the host prompt-cache size in MiB. The default is 8192; 0 disables it and -1 means no limit (PR #16391). `-np, --parallel N` defaults to -1, meaning auto. — [server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)
- Still open: #32123, "server slot discards the restored prompt if the LoRA is different for another call/model" (2026-11-12). — [#32123](https://github.com/ggml-org/llama.cpp/issues/32123)
- Still open: PR #33265, "implement save and restore functionality for LORA scales in slots" (2026-11-28). This suggests slot save/restore does not yet persist LoRA scales. — [PR #33265](https://github.com/ggml-org/llama.cpp/pull/33265)
- Still open: PR #33834, "server : apply the request lora to /v1/systemone" (2026-12-05). This suggests not every endpoint honours the request `lora` yet. — [PR #33834](https://github.com/ggml-org/llama.cpp/pull/33834)
- aLoRA support was added in PR #15327 (commit dated 2025-09-05). — [PR #15327](https://github.com/ggml-org/llama.cpp/pull/15327)

**How LoRA is computed; quantized bases; scale formula**
- `llm_graph_context::build_lora_mm()` works as follows. — [llama-graph.cpp](https://github.com/ggml-org/llama.cpp/blob/master/src/llama-graph.cpp)
  - It first computes the base result with `ggml_mul_mat_ext(ctx0, w, ...)` on the base weight, which may be quantized.
  - Then, for each active adapter, it computes `ggml_mul_mat(b, ggml_mul_mat(a, cur))`, applies `ggml_scale(scale)`, and does `ggml_add` onto the base result.
  - In other words, the LoRA is a separate low-rank matmul and is never merged into the quantized weights.
- MoE expert tensors use `build_lora_mm_id()` with the same alpha/rank scaling. Token embeddings go through an "input embeddings with optional lora" path. A TODO there warns of possible issues "similar to" PR #30160. — [llama-graph.cpp](https://github.com/ggml-org/llama.cpp/blob/master/src/llama-graph.cpp)
- Scale formula: `scale = alpha ? adapter_scale * alpha / rank : adapter_scale`, where `rank = b->ne[0]`. — [llama-adapter.h](https://github.com/ggml-org/llama.cpp/blob/master/src/llama-adapter.h)
- `llama_context::set_adapters_lora()` returns early if the adapters and scales are unchanged. Otherwise it rebuilds the adapter map and inserts only adapters with `scales[i] != 0.0f`. A scale-0 adapter therefore adds no graph ops at all. — [llama-context.cpp](https://github.com/ggml-org/llama.cpp/blob/master/src/llama-context.cpp)
- C API: `int32_t llama_set_adapters_lora(llama_context *ctx, llama_adapter_lora **adapters, size_t n_adapters, float *scales)`. Its comment says it only modifies the context if the adapters differ. Adapters are loaded with `llama_adapter_lora_init(model, path)` and freed with `llama_adapter_lora_free`. — [llama.h](https://github.com/ggml-org/llama.cpp/blob/master/include/llama.h)
- PR #30910, "lora : support prism.hadamard folded weights", was merged 2026-10-22. On Hadamard-folded weights the LoRA delta reads the un-rotated input. — [PR #30910](https://github.com/ggml-org/llama.cpp/pull/30910), [llama-graph.cpp](https://github.com/ggml-org/llama.cpp/blob/master/src/llama-graph.cpp)

**Backends and the rank-1 bug**
- #30576, "Eval bug: Rank-1 LoRA causes crash on load for CUDA/HIP", opened 2026-10-15. — [#30576](https://github.com/ggml-org/llama.cpp/issues/30576)
  - The repro used HIP on gfx1201 and gfx908, an LFM2.5-24B-A2B Q6_K base, and the "LFM2.5-24B-A2B-Uncensored-LoRA.gguf" adapter from the Hugging Face repo AtomicChat/LFM2.5-24B-A2B-Uncensored-GGUF, loaded with `--lora-scaled ...:1.75`.
  - The crash was `GGML_ASSERT(ncols % 2 == 0)` in `ggml-cuda/mmvf.cu`.
  - An AMD engineer explained the cause: on AMD, `MUL_MAT_ID` with float weights and up to 8 tokens always uses the MMVF kernel, which needs an even column count. The `lora_b` of a rank-1 adapter on expert weights has one column.
  - The fix, #32385, routes that case to the existing fallback. The issue was closed as completed on 2026-11-16.
- LoRA also runs on Metal and CPU: PR #31932 benchmarked LoRA on Apple M4 Metal and M4 CPU. — [PR #31932](https://github.com/ggml-org/llama.cpp/pull/31932)

**Performance data (limited)**
- PR #31932, "llama : skip LoRA scale when 1, add --fold-scale to convert_lora_to_gguf", is open. — [PR #31932](https://github.com/ggml-org/llama.cpp/pull/31932)
  - It notes that each LoRA matmul currently runs a separate `ggml_scale` to apply alpha/rank.
  - Skipping that op at scale 1.0 gave +6.0% to +7.1% prompt-processing speed on M4 Metal for small models (Gemma-3 270M, Qwen2.5 0.5B, Qwen3 0.6B, Qwen3.5 0.8B). Settings were rank 32, alpha 64, `-npp 512 -ntg 32`. CPU stayed within ±0.5%.
  - No decode (token generation) numbers are given.
  - ngxson said folding must happen at conversion time and be optional, because `(A@B)*s` and `A@(B*s)` differ numerically.
- PR #30964, "batched-bench : apply --lora adapters", is open, which implies `llama-batched-bench` currently ignores `--lora`. — [PR #30964](https://github.com/ggml-org/llama.cpp/pull/30964)

**Related conversion and draft-model items**
- #31879 (open): `convert_lora_to_gguf.py` ignores `use_rslora`, so rsLoRA adapters run sqrt(r) times too weak. The fix PR is #31882. — [#31879](https://github.com/ggml-org/llama.cpp/issues/31879)
- #33843 (open): the converter writes unmerged `attn_qkv`/`attn_gate` for Qwen3.5/Qwen4-family LoRAs, while the base GGUF has them merged. — [#33843](https://github.com/ggml-org/llama.cpp/issues/33843)
- PR #30433 fixed LoRA conversion with `--outtype auto`; merged 2026-10-13. — [PR #30433](https://github.com/ggml-org/llama.cpp/pull/30433)
- PR #30590, "common : apply lora_adapters to the MTP draft context", was closed without merge on 2026-10-15. This suggests MTP/speculative draft contexts do not get the LoRA. — [PR #30590](https://github.com/ggml-org/llama.cpp/pull/30590)
- `tools/export-lora` (static LoRA merge) exists on master. A bf16-base crash in it was fixed by PR #31609, merged 2026-11-03. — [tools dir](https://github.com/ggml-org/llama.cpp/tree/master/tools), [PR #31609](https://github.com/ggml-org/llama.cpp/pull/31609)

### Inferences
- **Safe toggle protocol on current master:**
  - Launch with `--lora-scaled abliteration.gguf:0.0`, not `--lora-init-without-apply`. The reporter showed this reproduces the base model exactly.
  - Send an explicit `"lora":[{"id":0,"scale":s}]` on *every* request, including `s=0.0` for "original".
  - Never rely on an omitted field or `"lora": []` meaning "off".
  - An explicit `{"id":0,"scale":0.0}` gives a non-empty map, so `construct_lora_list` applies 0.0 and `set_adapters_lora` drops the adapter from the graph. "Off" is then exactly the base model with zero LoRA compute.
- **Exact math for the rank-1 abliteration adapter:** set `lora_a = r̂ᵀW` and `lora_b = −r̂`, with GGUF alpha either 0 or equal to the rank (1), so that effective scale equals the request `scale`. Then scale α gives exactly `W − α·r̂r̂ᵀW`, and fractional α interpolates. The adapter can target token embeddings (input path), attention output, FFN down, and MoE expert down projections (`build_lora_mm_id`).
- **The switch itself is not the bottleneck; re-prefill is.** Changing adapters only rebuilds a small map and the graph, with no reload. On post-November-2026 builds, though, the first request after a scale change re-processes the whole prompt, because the slot cache is cleared. Re-prefill time is roughly context tokens divided by prompt-processing speed: for example, 20k tokens at 2,000 tok/s is about 10 s (illustrative arithmetic, not a measurement). A sub-1-second toggle is only realistic for short contexts, or when a cached state for the target config already exists.
- **Mitigations for long contexts:**
  - Run at least 2 slots (`-np 2`), so the "original" and "abliterated" states each keep their own KV. The scheduler already avoids reusing slots built with a different LoRA config.
  - Keep `--cache-ram` large, so switching *back* can restore the earlier state from host RAM.
  - Quantize the strength slider to a few values (for example 0, 0.25, 0.5, 0.75, 1). Every distinct float is a distinct config for caching and batching.
- **Use a build from after 2026-11-18,** for example v1.1.1 (released 2026-12-04) or newer bNNNN builds. That should pick up the cache-isolation fixes (#30367, #32434) and, presumably, the HIP rank-1 MoE fix (#32385). Older builds such as v0.4.0/b10088–b10121 were reported to *silently reuse* KV computed under the other adapter, which gives hybrid, incorrect outputs.
- **There is no opt-out for keeping "mixed" KV.** I found no flag that deliberately keeps KV across a non-aLoRA LoRA change. Reusing KV from model A to continue under model B is not equivalent to either model.
- **aLoRA could avoid re-prefill when turning ablation on.** The cache is kept on a base → aLoRA switch. Packaging the abliteration as an aLoRA (with invocation tokens) would therefore avoid re-prefill when turning ablation *on* mid-conversation, with the ablation applying only to later tokens. Turning it *off* still clears the cache. This is untested for abliteration semantics.
- **Rank-1 compute cost is tiny in FLOPs but not in op count.** The extra work is about (n_in + n_out) multiply-adds per token per adapted weight, versus n_in·n_out for the base matmul (about 0.05% for 4096×4096). However, each adapted tensor adds about 4 graph ops (two mul_mat, scale, add). With roughly 2–3 targeted tensors per layer, decode latency overhead may be measurable on GPUs due to kernel launch costs. No decode measurement was found. Measure with llama-server `timings`, since batched-bench does not apply LoRA yet.
- **Speculative decoding interaction:** if MTP/draft models are used, the draft context likely does not get the LoRA (#30590 was unmerged). That would affect acceptance rate, not correctness.

### Gaps
- No measured decode (token generation) overhead for a rank-1 LoRA on CUDA or Vulkan in llama.cpp was found.
- No Vulkan-specific LoRA validation or bug report was found among the 30 most recent LoRA-titled issues and PRs. That is weak evidence, not confirmation.
- The exact build numbers containing #30367, #32434 and #32385 were not determined. #32385's merge was inferred from #30576 closing as "completed", not checked directly.
- I did not locate the line where `/v1/chat/completions` parses `lora`; it is probably in the new `server-schema.cpp`. Support there rests on the README statement and the #28674 reporter's OAI-style usage.
- I did not verify whether invalid adapter IDs in `lora` raise an error elsewhere, for example in schema validation.

---

## 2. llama.cpp versioning in 2026, latest build, `llama_get_embeddings_layer_inp`, and `--fit` / `llama-fit-params`

### Takeaway
llama.cpp now has semver tags alongside the bNNNN build releases. The semver tags run v0.1.0 → v1.1.1. v1.0.0 was released 2026-11-13 with a Hugging Face blog post, and v1.1.1 on 2026-12-04. The latest published build is b13171 (2026-12-11).

`llama_get_embeddings_layer_inp` exists in `include/llama.h`, for per-layer residual-input capture. Automatic memory fitting exists too: `-fit/--fit`, which is on by default, plus the `llama-fit-params` tool. It originated in PR #16653 (December 2025).

### Cited Findings
- **Semver tags in the repo** (via `git ls-remote`, 2026-12-11): v0.1.0, v0.1.1, v0.1.2, v0.2.0, v0.3.0, v0.4.0, v0.4.1, v0.5.0, v0.6.0, v0.7.0, v0.8.0, v0.9.0, v1.0.0, v1.1.0, v1.1.1. There is also a tag named `v1.0.0-b12359-b1b770d`. Separately, `gguf-vX` tags exist for the Python gguf package. — [tags](https://github.com/ggml-org/llama.cpp/tags)
- **v1.0.0** GitHub release, published 2026-11-13. It links the blog post. Its notes say it removes the deprecated public API and promotes the NextN/speculative API to `llama.h`. They also list OCP FP8 KV caches, a host-memory MoE expert cache, and llama-server hardening (SSRF, CORS, DNS rebinding). — [v1.0.0 release](https://github.com/ggml-org/llama.cpp/releases/tag/v1.0.0), [HF blog](https://huggingface.co/blog/ggml-org/llama-cpp-v1)
- **v1.1.1** GitHub release, published 2026-12-04. It adds Qwen4-35B-A3B and other models and updates ggml to v1.2.0. — [v1.1.1 release](https://github.com/ggml-org/llama.cpp/releases/tag/v1.1.1)
- The `v0.1.0` tag has no GitHub release object; the API returned "Not Found". — [GitHub API releases/tags/v0.1.0](https://api.github.com/repos/ggml-org/llama.cpp/releases/tags/v0.1.0)
- **Build numbers continue alongside semver:**
  - The latest published release is **b13171**, at 2026-12-11T06:49Z. b13170 and b13159 were released the same day, and b13146 on 2026-12-10. — [releases](https://github.com/ggml-org/llama.cpp/releases)
  - The highest bNNNN *tag* seen via `git ls-remote` that day was b13190. Tags can exist before the release is published. — [tags](https://github.com/ggml-org/llama.cpp/tags)
- **Version strings now carry semver.** Bug reports show binaries printing `version: 0.4.0-dev (build 1, commit 5266f24)` ([#28674](https://github.com/ggml-org/llama.cpp/issues/28674)) and `version: 0.6.0-dev (build 0, commit 4fbc76d…)` ([#30576](https://github.com/ggml-org/llama.cpp/issues/30576)). b10088 printed `version: 1 (67b9b0e)` ([#28674](https://github.com/ggml-org/llama.cpp/issues/28674)).
- **`llama_get_embeddings_layer_inp` exists in master `llama.h`.** — [llama.h](https://github.com/ggml-org/llama.cpp/blob/master/include/llama.h)
  - `void llama_set_embeddings_layer_inp(ctx, uint32_t lid, bool value)` turns output of a layer's input embeddings on or off.
  - `float * llama_get_embeddings_layer_inp(ctx, uint32_t lid)` mirrors `llama_get_embeddings()`.
  - `void llama_set_embeddings_layer_inp_dev(ctx, bool value)` writes the enabled layer inputs to a device buffer `[n_layer_inp*n_embd, n_batch]` instead of host memory.
  - A nearby function, `llama_supports_embd_row`, refers to DFlash/DSpark decoder contexts.
- Related feature request #25577 (opened 2026-07-12, closed) asked for a generic layer-window hook that runs layers `[il_start, il_end)` with an injectable/extractable boundary residual. Open PR #33695 (Qwen4 DFlash2) also matches this API. — [#25577](https://github.com/ggml-org/llama.cpp/issues/25577), [PR #33695](https://github.com/ggml-org/llama.cpp/pull/33695)
- **`tools/fit-params` exists.** — [fit-params README](https://github.com/ggml-org/llama.cpp/blob/master/tools/fit-params/README.md)
  - Its README says llama.cpp binaries can automatically fit projected memory use to the free device memory, controlled by the `-fit`/`--fit` arguments.
  - Internally it calls `llama_params_fit` to adjust model and context params.
  - `llama-fit-params` prints the equivalent CLI arguments. The README's example output is `-c 4096 -ngl 48 -ot blk\.14\.ffn_(up|down|gate)_(ch|)exps=CPU,...`, after reporting "projected to use 61807 MiB … vs. 24077 MiB of free device memory".
- **Fit flags:** — [server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md), [arg.cpp](https://github.com/ggml-org/llama.cpp/blob/master/common/arg.cpp)
  - `-fit, --fit [on|off]`: default **on**; env `LLAMA_ARG_FIT`.
  - `-fitt, --fit-target MiB0,MiB1,...`: per-device margin, default 1024; env `LLAMA_ARG_FIT_TARGET`.
  - `-fitc, --fit-ctx N`: minimum context size `--fit` may set, default 4096; env `LLAMA_ARG_FIT_CTX`.
  - `-fitp, --fit-print [on|off]`: `llama-fit-params` only; env `LLAMA_ARG_FIT_ESTIMATE`.
- Origin PR #16653, "llama: automatically set parameters not set by the user in such a way that maximizes GPU utilization", was opened 2025-10-18 and merged 2025-12-15. Follow-up PR #18070, "fix early stop in params_fit if ctx is set", was merged 2025-12-16. — [PR #16653](https://github.com/ggml-org/llama.cpp/pull/16653), [PR #18070](https://github.com/ggml-org/llama.cpp/pull/18070)

### Inferences
- The tag `v1.0.0-b12359-b1b770d` suggests v1.0.0 corresponds to build b12359. Bug reports suggest v0.4.0 was around b10088–b10121, in September 2026.
- A product can pin a semver release (v1.1.1 or later) rather than a raw bNNNN build. However, most published releases are still bNNNN builds, several per day.
- `llama_get_embeddings_layer_inp` should let the platform compute the refusal direction natively in llama.cpp, without PyTorch. The approach is to capture per-layer residual inputs for harmful and harmless prompt sets and take the difference of means. The API is in master `llama.h`. Whether it is in a stable semver release was not checked.
- Because `--fit` is on by default, user-set `-ngl`/`-c` values are respected ("unset arguments" are adjusted). A rank-1 adapter's memory is negligible, so fit interaction is unlikely to matter.

### Gaps
- I could not determine the date of v0.1.0 or a stated semver policy or cadence.
- The PR that introduced `llama_get_embeddings_layer_inp` was not identified.
- Whether `--fit` accounts for LoRA adapter memory was not verified.

---

## 3. llama.cpp control vectors and steering: load-time vs runtime, directional ablation, steering endpoints

### Takeaway
On master, control vectors are additive (`x ← x + v`) and set only at load time via CLI flags. llama-server has no endpoint or per-request field for them. A host application can change them at runtime through the C API `llama_set_adapter_cvec`.

Three proposals exist and none is merged. Two are open: `GET/POST /cvectors` hot-swap (#24740) and a per-request `control_vector_scale` (#33268). The third, an inference-time orthogonal-projection ("directional ablation") mode, was proposed twice (#34010, #34305) and both PRs were closed unmerged in December 2026.

### Cited Findings
- CLI flags: — [server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md), [arg.cpp](https://github.com/ggml-org/llama.cpp/blob/master/common/arg.cpp)
  - `--control-vector FNAME` (comma-separated for several).
  - `--control-vector-scaled FNAME:SCALE,...`.
  - `--control-vector-layer-range START END` (inclusive).
- The server README documents control vectors only as CLI rows, with no cvec endpoint or request field. — [server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)
- **C API:** `int32_t llama_set_adapter_cvec(ctx, const float *data, size_t len, int32_t n_embd, int32_t il_start, int32_t il_end)`. Passing `data == NULL` clears the vector. Data is n_embd × n_layers starting at layer 1. — [llama.h](https://github.com/ggml-org/llama.cpp/blob/master/include/llama.h)
- PR #20381, "Reset graph on control vector change", was merged 2026-03-18. Runtime cvec changes now rebuild the graph. — [PR #20381](https://github.com/ggml-org/llama.cpp/pull/20381)
- **Per-architecture wiring is needed, and gaps keep appearing:**
  - Qwen3.5 / Qwen3-next lacked cvec support until PR #20653, merged 2026-03-18. — [PR #20653](https://github.com/ggml-org/llama.cpp/pull/20653)
  - Control vectors were silently ignored on hy_v4/hy_v4_flash (#33643) until PR #33644, merged 2026-12-04. — [#33643](https://github.com/ggml-org/llama.cpp/issues/33643)
  - qwen4exp got control vectors in PR #33786, merged 2026-12-05. — [PR #33786](https://github.com/ggml-org/llama.cpp/pull/33786)
- **PR #24740, "server : add GET/POST /cvectors for control vector hot-swap"**, was opened 2026-06-18 and is still open. It was rebased in October 2026 and its tests pass. — [PR #24740](https://github.com/ggml-org/llama.cpp/pull/24740)
- **PR #33268, "server : add per-request control_vector_scale and cache isolation"** (opened 2026-11-28), is open. — [PR #33268](https://github.com/ggml-org/llama.cpp/pull/33268)
  - It adds a request field `control_vector_scale` that multiplies the startup-loaded vectors. `0.0` disables steering for the request; omitted, `null` or `1.0` keeps current behaviour.
  - Slot KV and prompt-cache entries are keyed by scale, and slots with different scales are not batched, mirroring the LoRA pattern.
  - Requests cannot load files.
  - The bot review and author fixes from 2026-11-29 are visible; there is no merge yet.
- **Issue #32341** (opened 2026-11-15, open, no maintainer reply) argues that control vectors behave very differently from LoRAs in multi-turn chat. — [#32341](https://github.com/ggml-org/llama.cpp/issues/32341)
  - Its argument: the additive offset at every layer for every evaluated token is written into the KV cache, so the steered history amplifies the effect.
  - Reported KL divergence: 0.329 with 1 steered token of history, 0.474 with 8, and 0.567 with 128. A fully steered history had "1.7–3×" more effect.
  - An abliteration-style vector "grows stronger each turn".
  - The issue asks for cache invalidation on cvec change, runtime scale, and prefix-cache keying.
- **Directional ablation at inference time, not merged:** — [PR #34010](https://github.com/ggml-org/llama.cpp/pull/34010), [PR #34305](https://github.com/ggml-org/llama.cpp/pull/34305)
  - PR #34010 (closed 2026-12-07) proposed `--control-vector-ortho-dose DOSE` and `llama_set_adapter_cvec_ortho(ctx, ortho, dose)`. They compute `x ← x − dose·(x·r̂)·r̂` live on the FP32 residual using only standard ggml ops, with no backend-specific code.
  - Its stated motivation: static weight orthogonalization cannot fold into multi-stream residual architectures such as qwen4exp, and changing strength requires re-quantizing.
  - PR #34305 re-raised it and was closed the same day it opened (2026-12-10). Maintainer CISC said the template checker did not close #34010; its author did.
- `tools/cvector-generator` exists on master. repeng can export GGUF control vectors for llama.cpp via `vector.export_gguf`, referencing llama.cpp PR #5970. — [tools dir](https://github.com/ggml-org/llama.cpp/tree/master/tools), [repeng README](https://github.com/vgel/repeng)

### Inferences
- With stock llama-server there is no per-request steering knob of any kind. Rank-1 LoRA is the only upstream mechanism that offers per-request, no-reload strength control.
- Additive control vectors are the wrong primitive for refusal-direction *ablation*. Ablation needs projection, which is input-dependent, and #32341 documents compounding through the KV cache.
- A rank-1 LoRA that orthogonalizes weights is equivalent to running a genuinely abliterated model, including its KV history. It does not compound beyond what that model would do.
- A fork that carries the #34305 patch would give residual-stream ablation that also works for multi-stream-residual architectures. It would carry maintenance risk.

### Gaps
- I could not verify why #34010/#34305 were withdrawn, or whether a successor will land.
- I found no maintainer statements on #33268 or #24740 merge plans.
- I did not measure the runtime cost of `llama_set_adapter_cvec`.

---

## 4. Ollama, LM Studio, KoboldCpp, llamafile, Jan: per-request LoRA scale or runtime steering?

### Takeaway
None of these wrapper apps exposes per-request LoRA scale or runtime steering as of December 2026:
- **Ollama:** LoRA is fixed per model at creation and load. Hot-swap is an open request, and a hot-swap PR was closed unmerged. The current Modelfile reference no longer even documents `ADAPTER`.
- **KoboldCpp:** one text LoRA with a load-time multiplier.
- **llamafile:** now tracks recent llama.cpp, but its docs don't mention LoRA.
- **LM Studio and Jan:** unverified.

### Cited Findings
- **Ollama docs:** the Modelfile reference on `main` (`docs/modelfile.mdx`) lists FROM, PARAMETER, TEMPLATE, SYSTEM, LICENSE, MESSAGE, CAPABILITY and REQUIRES. The string "adapter" appears nowhere in it, and `docs/import.mdx` doesn't mention adapters or LoRA either. — [modelfile.mdx](https://github.com/ollama/ollama/blob/main/docs/modelfile.mdx), [import.mdx](https://github.com/ollama/ollama/blob/main/docs/import.mdx)
- **Ollama history:**
  - PR #290 implemented loading ggml LoRA adapters through the Modelfile; merged 2023-08-11. — [PR #290](https://github.com/ollama/ollama/pull/290)
  - PR #7667, "Support Multiple LoRa Adapters", merged 2024-11-27. — [PR #7667](https://github.com/ollama/ollama/pull/7667)
  - Issue #9548, "Support hot-swapping for LoRA adapters", has been open since 2025-03-06. — [#9548](https://github.com/ollama/ollama/issues/9548)
  - PR #14032, "llm: support multiple LoRA adapters and hot-swapping" (opened 2026-02-02), was closed unmerged. — [PR #14032](https://github.com/ollama/ollama/pull/14032)
  - Still open: PR #17377 (safetensors base models and float `lora_alpha`, 2026-07-24) and PR #19943 (PEFT LoRA in mlxrunner, 2026-11-27). — [PR #17377](https://github.com/ollama/ollama/pull/17377), [PR #19943](https://github.com/ollama/ollama/pull/19943)
- **KoboldCpp:** — [koboldcpp.py](https://github.com/LostRuins/koboldcpp/blob/concedo/koboldcpp.py)
  - The text model gets `inputs.lora_filename = args.lora[0]`, so only the first `--lora` path is used, and `inputs.lora_multiplier = args.loramult`, both at load.
  - The GUI has a `loramult` field, default 1.0.
  - Runtime-dynamic LoRA handling (`lora_dynamic`, commented "accept changes at runtime") applies only to image-generation (Stable Diffusion) LoRAs.
- **llamafile:** versions from 0.10.0 use a new build system "aimed at keeping our code more easily aligned with the latest versions of llama.cpp". The README badge pins llama.cpp commit 7f5ee54. The README does not mention LoRA. — [llamafile README](https://github.com/mozilla-ai/llamafile/blob/main/README.md)
- **LM Studio:** no official LM Studio document confirming LoRA adapter support was found.
  - A third-party site claims LM Studio can apply pretrained LoRA adapters but not train them, as of April 2026. — [PromptQuorum (third-party)](https://www.promptquorum.com/local-llms/lm-studio-advanced-features)
  - LM Studio changelog entries in search results do not mention LoRA. — [LM Studio changelog](https://lmstudio.ai/changelog/lmstudio)

### Inferences
- For a toggle that works per request, the platform should spawn and drive `llama-server` (or link libllama) directly rather than build on Ollama, LM Studio or KoboldCpp.
- Whatever Ollama does internally, it offers no per-request strength. Its last hot-swap attempt (#14032) was not merged.
- llamafile ≥0.10 probably inherits llama-server's LoRA flags, because it tracks recent llama.cpp. This is unverified.

### Gaps
- I could not confirm from source whether Ollama's `ADAPTER` is merged into the weights or applied as a runtime llama.cpp LoRA at fixed scale 1.0. Its runner file paths 404'd on `main`, and the docs no longer describe `ADAPTER`. The request's claim that it is "merged at load" is therefore **unverified**. Either way, there is no per-request control.
- LM Studio: no authoritative source on LoRA support.
- Jan: not researched; no source found in this pass.
- llamafile: LoRA flag support not verified.

---

## 5. vLLM and SGLang: per-request LoRA, minimum rank, Windows, dynamic loading

### Takeaway
Both engines select adapters per request by name, and both can load and unload adapters at runtime through HTTP endpoints. Neither documents a per-request *scale*, so a strength slider would need one pre-scaled adapter per step. vLLM explicitly supports rank 1 (`max_lora_rank` choices include 1). vLLM does not support Windows natively (WSL or community forks only). SGLang's Windows status was not verified.

### Cited Findings
- **vLLM, per request:** start the server with `--lora-modules {name}={path} ...`, then send `"model": "<lora-name>"` in OpenAI-API requests. — [vLLM LoRA docs](https://github.com/vllm-project/vllm/blob/main/docs/features/lora.md)
- **vLLM, dynamic loading:** — [vLLM LoRA docs](https://github.com/vllm-project/vllm/blob/main/docs/features/lora.md)
  - Set `VLLM_ALLOW_RUNTIME_LORA_UPDATING=True`, then use `POST /v1/load_lora_adapter` and `POST /v1/unload_lora_adapter`.
  - Alternatively, use LoRAResolver plugins: `lora_filesystem_resolver` with `VLLM_LORA_RESOLVER_CACHE_DIR`, or `lora_hf_hub_resolver` with `VLLM_LORA_RESOLVER_HF_REPO_LIST`, enabled via `VLLM_PLUGINS`. These load an adapter on first request by name.
- **vLLM ranks:** `MaxLoRARanks = Literal[1, 8, 16, 32, 64, 128, 256, 320, 512]` and `max_lora_rank` defaults to 16. A separate `max_expert_lora_rank` for routed MoE experts must be ≤ `max_lora_rank`. — [vllm/config/lora.py](https://github.com/vllm-project/vllm/blob/main/vllm/config/lora.py)
- **vLLM Windows:** the docs say vLLM does not support Windows natively and point to WSL or community-maintained forks. The link is to a SystemPanic-org repository; the URL was truncated in my fetch. — [vLLM GPU install docs](https://github.com/vllm-project/vllm/blob/main/docs/getting_started/installation/gpu.md)
- vLLM LoRA docs show no per-request scale option. — [vLLM LoRA docs](https://github.com/vllm-project/vllm/blob/main/docs/features/lora.md)
- **SGLang server args:** — [SGLang LoRA docs](https://docs.sglang.io/advanced_features/lora.html), [sglang lora args](https://github.com/sgl-project/sglang/blob/main/python/sglang/srt/arg_groups/fields/lora.py)
  - `--enable-lora` is set automatically if `--lora-paths` is given.
  - `--lora-paths` accepts `<PATH> | <NAME>=<PATH> | {"lora_name":str,"lora_path":str,"pinned":bool}`.
  - `--max-loras-per-batch` defaults to 8 and counts the base model as one slot.
  - `--max-loaded-loras` must be ≥ `max-loras-per-batch`.
  - `--lora-backend` is `triton` or `csgmv`. The docs say csgmv is the default but are internally inconsistent on this.
  - `--max-lora-rank` is inferred if unset; the docs give no minimum rank.
  - `--lora-target-modules` can be inferred or set to `all`.
  - Also `--lora-eviction-policy lru|fifo` and `--max-lora-chunk-size 16|32|64|128` (csgmv only).
- **SGLang per request:** native `/generate` takes `"lora_path": ["lora0", None]`, one entry per input, with `None` meaning the base model. The OpenAI API uses `model:adapter-name`, for example `qwen/qwen2.5-0.5b-instruct:adapter_a`. — [SGLang LoRA docs](https://docs.sglang.io/advanced_features/lora.html)
- **SGLang dynamic loading:** — [SGLang LoRA docs](https://docs.sglang.io/advanced_features/lora.html)
  - `/load_lora_adapter` takes `{lora_name, lora_path, pinned?}` and `/unload_lora_adapter` takes `{lora_name}`.
  - These are admin endpoints. They need `SGLANG_ADMIN_API_KEY` or `--admin-api-key` plus a Bearer header; without one they return 403.
  - Dynamically loaded adapters must match or be smaller than the startup shape (rank and target modules).
  - At most `max-loras-per-batch − 1` adapters can be pinned.
- The SGLang LoRA docs mention neither a per-request scale nor Windows. — [SGLang LoRA docs](https://docs.sglang.io/advanced_features/lora.html)

### Inferences
- To emulate a strength slider on vLLM or SGLang, register N adapters with `lora_B` pre-multiplied, for example `abl_000/025/050/075/100`. Select one by model name, and treat "off" as the base model name.
- Both engines are Linux/CUDA-first. On a Windows-first desktop they would need WSL2, which adds packaging complexity compared with llama.cpp.
- In vLLM, rank 1 should work with `--max-lora-rank 1`, but adapters are padded to the configured slot rank.

### Gaps
- I did not verify whether vLLM's and SGLang's prefix caches are keyed by LoRA ID; I believe they are, but have no source.
- SGLang's native Windows status was not verified.
- Neither engine was checked for GGUF + LoRA, which matters if the same GGUF quants are to be reused.

---

## 6. ExLlamaV2/V3, MLC-LLM, mistral.rs: LoRA hot-swap and per-request support

### Takeaway
**mistral.rs** has the most complete per-request LoRA support outside llama.cpp:
- A per-request `"adapter"` field, or the alias as `model`.
- Runtime load, unload and in-place replacement endpoints.
- LoRA on top of GGUF, ISQ and UQFF bases.
- **No per-request scale.** Adapters must be in PEFT safetensors format.

The others are weaker:
- **ExLlamaV2:** folds the LoRA scale into the weights at load time, so it is not per request. TabbyAPI exposes LoRA list and load routes.
- **ExLlamaV3 and MLC-LLM:** no LoRA support found in their READMEs or package exports.

### Cited Findings
- **mistral.rs startup flags:** — [mistral.rs LoRA docs](https://docs.mistralrs.dev/guides/customize/lora-adapters/)
  - `mistralrs serve -m <base> --lora code=<repo> --lora math=./math-adapter` sets case-sensitive aliases.
  - `--enable-lora` starts the server with no adapters.
  - `--lora-modules '{"name":...,"path":...,"revision":...}'` pins a revision.
- **mistral.rs per request:** send `"adapter": "code"`, or `"model": "code"`, but not both. `"adapter": {"generation": "<id>"}` pins an exact version, and responses report `adapter_generation`. — [mistral.rs LoRA docs](https://docs.mistralrs.dev/guides/customize/lora-adapters/)
  - Supported on Chat Completions, Completions and Responses.
  - Not supported on Embeddings or Anthropic Messages.
  - An unknown alias returns an error.
- **mistral.rs runtime updates:** — [mistral.rs LoRA docs](https://docs.mistralrs.dev/guides/customize/lora-adapters/)
  - Set `MISTRALRS_ALLOW_RUNTIME_LORA_UPDATING=1`, then use `POST /v1/load_lora_adapter`, `POST /v1/unload_lora_adapter` and `GET /v1/lora_adapters`.
  - `"load_inplace": true` replaces an alias's adapter, optionally conditioned on `expected_generation`.
  - Runtime loads read local PEFT directories only, containing `adapter_config.json` and `adapter_model.safetensors`.
  - Runtime updates do not work with tensor parallelism.
  - The endpoints have no built-in authentication.
- **mistral.rs formats and limits:** — [mistral.rs LoRA docs](https://docs.mistralrs.dev/guides/customize/lora-adapters/)
  - The docs say adapters run "on top of" safetensors, ISQ, UQFF or GGUF bases. Some architectures cannot take adapters in GGUF form: Llama, Mistral 3, DeepSeek V2, GLM-4 and Granite.
  - Defaults: `--lora-max-adapters 16`, `--lora-max-rank 256`, `--lora-max-bytes` 8 GiB.
  - Standard LoRA and rsLoRA are supported. DoRA, aLoRA, QALoRA, PiSSA and OLoRA are rejected.
  - No per-request scale is mentioned.
  - X-LoRA mixes adapters per token through a trained classifier. It has no per-request selection and cannot be combined with `--lora`.
  - Activation steering and control vectors are not mentioned.
- The mistral.rs README lists "LoRA & X-LoRA with per-request LoRA selection" and includes Windows (PowerShell) install instructions. — [mistral.rs README](https://github.com/EricLBuehler/mistral.rs/blob/master/README.md)
- **ExLlamaV2:** — [exllamav2/lora.py](https://github.com/turboderp-org/exllamav2/blob/master/exllamav2/lora.py)
  - `ExLlamaV2Lora(model, ..., lora_scaling=1.0)` multiplies `lora_scaling` by `lora_alpha / lora_r`.
  - At load it multiplies the `lora_B` tensor in place by that scaling (`tensor.mul_(self.lora_scaling)`).
  - It has an `unload()` method.
- **TabbyAPI** (ExLlama server) routes: `GET /v1/loras` and `/v1/lora/list` list LoRAs in the LoRA directory (an admin key is needed to see all of them), and `/v1/lora` shows the currently loaded LoRAs. — [tabbyAPI router.py](https://github.com/theroyallab/tabbyAPI/blob/main/endpoints/core/router.py)
- **ExLlamaV3:** no "lora" string in the README or in `exllamav3/__init__.py` exports. — [exllamav3 README](https://github.com/turboderp-org/exllamav3/blob/master/README.md), [exllamav3 __init__.py](https://github.com/turboderp-org/exllamav3/blob/master/exllamav3/__init__.py)
- **MLC-LLM:** no LoRA mention in the README. — [mlc-llm README](https://github.com/mlc-ai/mlc-llm/blob/main/README.md)

### Inferences
- mistral.rs could implement the toggle as "select adapter alias or base per request", with a quantized slider made of several pre-scaled PEFT adapters. Rust code and published Windows install instructions make it the most plausible non-llama.cpp Windows candidate. It needs PEFT safetensors adapters rather than GGUF LoRA, and its GGUF-LoRA architecture exclusions (including Llama) need checking against the target models.
- In ExLlamaV2, changing strength means reloading the adapter. For rank 1 that is fast, but it is global, not per request.

### Gaps
- I did not verify mistral.rs Windows + CUDA build or runtime status beyond the presence of PowerShell install docs.
- I did not check mistral.rs KV-cache behaviour across adapter switches.
- ExLlamaV2 per-job LoRA in the dynamic generator, the ExLlamaV3 LoRA roadmap, and MLC-LLM LoRA status were not verified.

---

## 7. Projects implementing runtime refusal-direction ablation or steering hooks, and their performance

### Takeaway
No mainstream local engine ships native inference-time directional ablation; the llama.cpp attempt (#34010/#34305) was closed unmerged.
- **EasySteer:** the leading high-performance runtime steering framework, but it is a vLLM fork (Linux-oriented).
- **repeng:** produces additive control vectors exportable to llama.cpp GGUF.
- **heretic:** automates weight-space abliteration.
- **Precedent:** a public GGUF "Uncensored" rank-1 LoRA shipped as a separate file next to an unmodified base, used through llama.cpp's `--lora-scaled`.

### Cited Findings
- **EasySteer** is built on vLLM: a `vllm-steer/` fork with a steering engine (`vllm.steer_vectors`). — [EasySteer README](https://github.com/ZJU-REAL/EasySteer), [arXiv 2509.25175](https://arxiv.org/abs/2509.25175)
  - v0.29.0 was released 2026-09-10, based on vLLM v0.29.0.
  - The paper was accepted to EMNLP 2026 System Demonstrations.
  - The README reports "10.8-22.3× speedups over the compared steering frameworks through vLLM integration".
  - Install means `pip install vllm==0.29.0` plus an rsync overlay of the fork's Python files; reinstalling vLLM reverts it.
- **repeng** is a Python library that generates control vectors with representation engineering. Vectors can be exported with `export_gguf` for llama.cpp's control-vector support (PR #5970). — [repeng README](https://github.com/vgel/repeng)
- **heretic** implements directional ablation ("abliteration"), including projected abliteration and norm-preserving (MPOA) variants, in `abliteration.py`. It exports modified models and lists other abliteration implementations (FailSpy's abliterator.py, AutoAbliteration, wassname's Abliterator). Its README does not mention LoRA export. — [heretic README](https://github.com/p-e-w/heretic)
- **llama.cpp live orthogonal-projection proposal:** `x ← x − dose·(x·r̂)·r̂` using standard ggml ops, closed unmerged (see question 3). — [PR #34305](https://github.com/ggml-org/llama.cpp/pull/34305)
- **Precedent:** the Hugging Face repo AtomicChat/LFM2.5-24B-A2B-Uncensored-GGUF ships `lora/LFM2.5-24B-A2B-Uncensored-LoRA.gguf`. A maintainer comment describes it as a rank-1 LoRA on expert weights, and it was run with `--lora-scaled ...:1.75` on a base GGUF. — [#30576](https://github.com/ggml-org/llama.cpp/issues/30576)

### Inferences
- **The rank-1 LoRA design has a public precedent** (the AtomicChat adapter) and is the only approach that works with stock llama-server per request today.
- **Residual-stream projection is the alternative,** via the #34305 patch in a fork or EasySteer on vLLM. Its advantage is no weight-space approximation for multi-stream-residual architectures. Its costs are a fork (llama.cpp) or Linux/vLLM (EasySteer).
- **Additive steering (repeng, control vectors) is not a substitute for ablation.** It also compounds through the KV cache in multi-turn chat (#32341).
- **llama.cpp's own tools could cover the offline pipeline:**
  - Capture residuals with `llama_get_embeddings_layer_inp`.
  - Build the rank-1 GGUF LoRA, using the GGUF writer from `convert_lora_to_gguf`/gguf-py.
  - Optionally produce a merged static model with `llama-export-lora`.

  `tools/cvector-generator` also exists, but it produces additive vectors.

### Gaps
- The `steering-vectors` library, transformers forward hooks, nnsight, pyvene and TransformerLens were not researched in this pass: no sources were collected on their runtime performance.
- EasySteer's Windows support and absolute latency overhead (as opposed to relative speedup) were not verified.
- Whether heretic can emit its result as a LoRA, rather than merged weights, was not verified from its README.
- I found no benchmark comparing a rank-1 LoRA, residual projection and merged abliterated weights in terms of quality or speed.
