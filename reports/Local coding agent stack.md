# Rank-1 Toggles Work, but the Seams Leak

As of December 2026, each of the five planned features has usable open-source building blocks. No project combines them, and the hard problems are in how the pieces connect, not in the math. The core idea holds. Heretic's own code writes directional abliteration as an exact rank-1 LoRA (ΔW = −λ·r·rᵀW). A Linux prototype, heretic-gguf, already exports such adapters for llama.cpp. Stock llama-server can change an adapter's scale on each request without reloading the model. The weak point is the "one-second" switch. Any change to the LoRA setup throws away the server's cached KV state, so switching mid-conversation means reprocessing the whole prompt. On a 4 GB laptop that processes prompts at about 65 tokens/s, that takes about 15 seconds for a 1,000-token prompt and minutes for a long agent context. llama-server's documented "off" settings are also still buggy on master. Creating an abliteration depends on AGPL-3.0 code. Its upstream, Heretic, was archived on 28 November 2026. The maintained fork is a two-week-old release candidate from a company that sells abliterated models. Abliterating the models worth running currently takes 24–96 GiB of VRAM, far beyond the 4–8 GB machines the product targets. The protection layer can be built from permissively licensed parts: Anthropic's sandbox-runtime, OpenAI Codex's sandbox and network proxy, mitmproxy, and Microsoft's new MXC. But Windows containment is still alpha-grade, with documented bypasses that include DNS exfiltration, and abliteration removes the model-level refusals those designs count on as a backstop. Hardware-aware onboarding is the most mature area. However, the leading engine for models larger than RAM, colibri, has no LoRA support, so llama.cpp is the only engine that can serve both the toggle and oversized models. For the agent harness, the evidence favors a lean Rust core with a fixed prompt under 2k tokens that reuses Codex's Apache-2.0 crates, rather than forking a whole existing harness.

## Heretic's archival leaves abliteration on young AGPL forks

The reference tool is **Heretic**, licensed **AGPL-3.0-or-later**. It automates abliteration by pairing a pluggable weight modifier with an Optuna TPE optimizer that minimizes refusals and KL divergence, over 100 trials by default ([Heretic repo](https://github.com/p-e-w/heretic); [default config](https://raw.githubusercontent.com/p-e-w/heretic/master/config.default.toml)). The 46.7k-star repository was **archived read-only on 28 November 2026** with no named successor, three weeks after its final release, v2.1.0 ([Heretic repo](https://github.com/p-e-w/heretic); [releases](https://github.com/p-e-w/heretic/releases)). The history that matters here starts with v1.2.0 in February 2026. That release rebuilt the engine around PEFT LoRA layered over untouched base weights, with 4-bit quantization support. Since then the export menu has offered "Export the LoRA only (can be merged later)", and v1.4.0 fixed LoRA export ([releases](https://github.com/p-e-w/heretic/releases); [main.py](https://raw.githubusercontent.com/p-e-w/heretic/master/src/heretic/main.py)). The directional-ablation code writes `lora_B = −λv` and `lora_A = vᵀW`, which is exactly the proposed rank-1 form. **Two defaults break it**. The shipped `row_normalization = "full"` setting (norm-preserving) is approximated with a rank-3 randomized SVD. And the 2.x default modifier, ARA (Arbitrary-Rank Ablation), learns a **rank-50** LoRA ([abliteration.py](https://raw.githubusercontent.com/p-e-w/heretic/master/src/heretic/modifiers/abliteration.py); [default config](https://raw.githubusercontent.com/p-e-w/heretic/master/config.default.toml)). An app that wants exact rank-1 adapters must select the `Abliteration` modifier with `none` or `pre` normalization. Upstream has no GGUF or llama.cpp path at all and needs Python 3.10+ and PyTorch 2.6+. Its Windows support amounts to one v2.0.0 fix for a Windows UnicodeEncodeError plus Windows test hashes ([releases](https://github.com/p-e-w/heretic/releases)).

**Oathburn** is the maintained drop-in replacement. It describes itself as "Heretic 2.1.0 plus the fixes that were still waiting in Heretic's pull request queue." It is published by Oathbreaker (Formacha LLC), a company that sells hosted abliterated models through a paid API ([Oathburn repo](https://github.com/Oathbreaker-AI/oathburn); [announcement](https://discuss.huggingface.co/t/oathburn-a-maintained-fork-of-heretic-automatic-abliteration-archived-on-28-nov/192864)). It is AGPL-3.0-or-later and has shipped only release candidates, the latest being 2.2.0rc2 on 29 November 2026. Heretic configs and environment variables keep working. It adds configurable layer targeting, capture of MoE shared-expert activations, a changed chain-of-thought recheck, and re-scoring of top trials on merged models. Model cards credit Oathburn unless `oathbreaker_credit = false` is set ([PyPI](https://pypi.org/project/oathburn/); [announcement](https://discuss.huggingface.co/t/oathburn-a-maintained-fork-of-heretic-automatic-abliteration-archived-on-28-nov/192864)). Its README, forum post and PyPI page say nothing about LoRA export, GGUF or Windows. It probably inherits Heretic's adapter export, but that is unverified.

The project closest to this platform's design is **heretic-gguf** (MoriNoNushi), which ports Heretic's method into llama.cpp ([MoriNoNushi/heretic-gguf](https://github.com/MoriNoNushi/heretic-gguf); [kabachuha fork](https://github.com/kabachuha/heretic-gguf)):

| What it does | Limits and caveats |
|---|---|
| Measures difference-of-means directions with a custom harness | Harness must be built against a pinned llama.cpp commit |
| Evaluates each trial as a hot-swapped **rank-1 LoRA GGUF** over the untouched quantized file | Supports only DeepSeek-V4-Flash and Qwen3.6-35B-A3B (the latter validated end-to-end) |
| Exports a "lossless" adapter for `llama-server --lora` | Rejects IQ-family quants; other K-quants use a slow dequantization fallback |
| | AGPL; 22 stars, a single commit; Linux only (needs `/dev/shm`) |

abliterix is another AGPL Heretic derivative (v1.12.2, August 2026). It advertises "reversible LoRA adapters, direct weight projections, or runtime steering hooks" but documents no LoRA or GGUF export ([PyPI abliterix](https://pypi.org/project/abliterix/)). Two permissively licensed implementations exist, and neither can be a product foundation. FailSpy's abliterator (MIT) calls itself "exceedingly barebones". Sumandora's tool (Apache-2.0) is "a crude, proof-of-concept implementation", tested on a 6 GB GPU with mostly sub-3B models ([FailSpy](https://github.com/FailSpy/abliterator); [Sumandora](https://github.com/Sumandora/remove-refusals-with-transformers)). A third route imports existing abliterations. mergekit-extract-lora has turned abliterated models into LoRAs of rank 32–64 since 2024, and ggml-org hosts GGUF versions of such adapters ([mlabonne LoRA](https://huggingface.co/mlabonne/Llama-3-70B-Instruct-abliterated-LORA); [ggml-org collection](https://huggingface.co/collections/ggml-org/gguf-lora-adapters)). Plain abliteration only needs rank 1.

| Tool | License | Status, Dec 2026 | Toggle-relevant output | Platform limits |
|---|---|---|---|---|
| Heretic | AGPL-3.0-or-later | Archived 28 Nov 2026; final v2.1.0 | PEFT LoRA-only export; exact rank-1 only with `Abliteration` + `none`/`pre` | No GGUF; Python 3.10+, PyTorch 2.6+; Windows test hashes since v2.0.0 |
| Oathburn | AGPL-3.0-or-later | 2.2.0rc2 pre-release (29 Nov 2026), 421 stars | Presumed same as Heretic (unverified) | "a run needs a capable GPU"; no Windows statement |
| heretic-gguf | AGPL-3.0-or-later | 1 commit, 22 stars, no releases | Rank-1 GGUF LoRA for `llama-server --lora`, described as lossless | Linux and `/dev/shm`; two MoE architectures; no IQ quants |
| abliterix | AGPL-3.0-or-later | v1.12.2 (Aug 2026) | "Reversible LoRA adapters" and runtime hooks; export format undocumented | bnb 4/8-bit paths |
| FailSpy abliterator | MIT | "exceedingly barebones" | `.pth` only | TransformerLens; Llama-3 presets |
| Sumandora remove-refusals | Apache-2.0 | "crude, proof-of-concept" | Not stated | 6 GB GPU, mostly <3B models |

Two structural problems follow. The first is licensing. Every maintained tool is AGPL. The low-friction pattern is to ship the tool unmodified and run it as a separate process, which is how one MIT-licensed agent framework says it uses the similar OBLITERATUS tool ([Hermes skill doc](https://hermes-agent.nousresearch.com/docs/user-guide/skills/optional/mlops/mlops-obliteratus)). Linking or modifying the code inside the app brings AGPL obligations, which counsel should confirm.

The second problem is more serious: **creating an abliteration needs far more hardware than running the model**. Heretic's author quotes 30–40 minutes for a 4B model on an RTX 3090 ([Heretic repo](https://github.com/p-e-w/heretic)). Abliterating Qwen3.6-35B-A3B, stock Heretic peaked at **96 GiB of VRAM** in bf16. heretic-gguf's quantized path cut that to about **24 GiB**, which is still six times a 4 GB laptop GPU ([kabachuha/heretic-gguf](https://github.com/kabachuha/heretic-gguf)). Oathburn's README says plainly that "a run needs a capable GPU" ([Oathburn repo](https://github.com/Oathbreaker-AI/oathburn)).

A clean-room alternative is possible in principle. The difference-of-means method is published ([Arditi et al.](https://arxiv.org/abs/2406.11717)). llama.cpp master now exposes per-layer residual capture through `llama_get_embeddings_layer_inp`. Its C API (`llama_adapter_lora_init`, `llama_set_adapters_lora`) loads and applies adapters at runtime without reloading the model ([llama.h](https://github.com/ggml-org/llama.cpp/blob/master/include/llama.h)). Together these would let a permissively licensed, PyTorch-free pipeline compute a single refusal direction on the user's exact GGUF, using no more memory than inference. Nobody has published such a pipeline. Skipping Heretic's 100-trial search also gives up the refusal-vs-damage trade-off that built Heretic's reputation. By its author's measurement on gemma-3-12b-it, Heretic reached 3/100 refusals at KL 0.16, while two earlier abliterations reached the same refusal count at KL 0.45 and 1.04 ([v1.0.1 README](https://raw.githubusercontent.com/p-e-w/heretic/v1.0.1/README.md)).

### One direction still works, but each adapter needs a quality gate

The 2024 finding that refusal "is mediated by a one-dimensional subspace, across 13 popular open-source chat models up to 72B parameters" has been refined rather than overturned ([Arditi et al.](https://arxiv.org/abs/2406.11717)). ICML 2025 work describes refusal as a multi-dimensional "concept cone" ([Wollschläger et al.](https://arxiv.org/abs/2502.17420)). Yet DreamFast compared twelve community abliterations of a 2026 model, Qwen 3.8 27B. The best variant used a single direction and cut explicit refusals from 381/400 to **2/400, losing 0.6 points on HumanEval at KL 0.068** ([DreamFast report](https://huggingface.co/DreamFast/Qwen-3.8-27b-abliterlitics)). In the same report, ten of the twelve variants stayed within ±3 points on HumanEval, but one variant made with OBLITERATUS lost **33.6 points** (KL 1.54). A December 2025 study of 16 models found that Heretic's default runs lost 7.81 points on GSM8K on average across three models, and Yi-1.5-9B lost 18.81 ([arXiv 2512.13655](https://arxiv.org/html/2512.13655v1)). Both evaluations are by a single author, with one run per configuration.

Newer releases are not uniformly harder to abliterate. A November 2026 study of five release pairs found that, after direction-based removal, the newer model kept between −1 and +37 points more refusal, depending on the pair, the method and the trial budget. It also found that keyword-based refusal counting, Heretic's default scorer, differed from judged refusal by a mean of 7 points per model ([arXiv 2611.17846](https://arxiv.org/abs/2611.17846)). Defenses such as extended-refusal fine-tuning, which kept refusal above 90% after abliteration, suggest some future models will resist single-direction removal ([arXiv 2505.19056](https://arxiv.org/pdf/2505.19056)).

The practical consequence is that the app cannot rely on a tool's reputation. Every generated adapter needs an acceptance gate with three checks:
- **A KL cap.** In DreamFast's data, variants below about 0.1 showed negligible benchmark changes, and those near 1.5 lost a lot.
- **A quick coding regression subset.**
- **A judged refusal check.** It should judge responses rather than count keywords.

## A rank-1 adapter toggles per request, but re-prefill sets the real clock

For plain directional ablation on the attention-output and MLP-down projections, W′ = (I − λr rᵀ)W equals W + BA exactly, with B = −λr and A = rᵀW. The toggle therefore needs no approximation. Arditi et al. show that editing the weights this way is equivalent to ablating the direction at inference time. That equivalence assumes the embedding matrix and any output biases are edited too ([Arditi et al. v3](https://arxiv.org/html/2406.11717v3)). Heretic and heretic-gguf deliberately skip embeddings ([abliteration.py](https://raw.githubusercontent.com/p-e-w/heretic/master/src/heretic/modifiers/abliteration.py)). A LoRA cannot change biases, so architectures with output-projection biases keep a small constant component along the refusal direction. This research did not establish which current architectures have such biases.

Three more caveats make adapters **specific to one model and one quant**:
- **Norm-preserving variants are not rank-1.** heretic-gguf calls its own `full` mode "exact but slow", defaults to the rank-1 `pre` mode, and offers a `verify` command to check the difference ([heretic-gguf](https://github.com/kabachuha/heretic-gguf)).
- **A must be computed from the dequantized weights of the exact GGUF the adapter will sit on.** Otherwise a residual about the size of the quantization error remains along r.
- **MoE experts need 3-D per-expert LoRA tensors.** The individual experts' directions cannot be measured; only their strengths can be tuned ([heretic-gguf](https://github.com/kabachuha/heretic-gguf)).

The payoff is size. Take a 36-layer model with 4,096-wide attention and a 12,288-wide FFN. A rank-1 adapter on both projections has about 0.88M parameters, roughly **1.8 MB at F16**, which is small enough to keep one per model, quant and strength setting.

Stock llama-server already does the switching. Adapters load at startup with `--lora` or `--lora-scaled FNAME:SCALE`. Each request can then carry `"lora": [{"id": 0, "scale": s}]`, and adapters left out of the list default to scale 0 ([server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)). Internally, the LoRA runs as a separate low-rank multiply whose result is added to the base layer's output; it is never merged into the quantized weights. `set_adapters_lora` only inserts adapters with a nonzero scale, so "off" adds **zero graph operations** ([llama-graph.cpp](https://github.com/ggml-org/llama.cpp/blob/master/src/llama-graph.cpp); [llama-context.cpp](https://github.com/ggml-org/llama.cpp/blob/master/src/llama-context.cpp)). The effective scale is `adapter_scale × alpha / rank`. That is why heretic-gguf sets alpha equal to rank and builds the per-layer strength into B ([llama-adapter.h](https://github.com/ggml-org/llama.cpp/blob/master/src/llama-adapter.h); [heretic-gguf](https://github.com/kabachuha/heretic-gguf)).

The design has a public precedent. The Hugging Face repo AtomicChat/LFM2.5-24B-A2B-Uncensored-GGUF ships a rank-1 "uncensored" LoRA next to an unmodified base model, run with `--lora-scaled …:1.75`. That adapter also crashed AMD HIP builds on load with `GGML_ASSERT(ncols % 2 == 0)`, because a rank-1 `lora_b` has one column. The issue stayed open until a fix closed it on 16 November 2026 ([llama.cpp #30576](https://github.com/ggml-org/llama.cpp/issues/30576)). Rank 1 is an edge case for GPU kernels, and edge cases break.

The documented ways to turn an adapter off are unreliable. Issue #28674 showed two bugs:
- `--lora-init-without-apply` leaves adapters at scale 1.0.
- `"lora": []` is treated like an omitted field, which means "use the global config".

A bot closed the issue as stale on 25 October 2026. The fix, PR #28707, was still **unmerged on 11 December 2026**, and master code confirms both behaviors ([#28674](https://github.com/ggml-org/llama.cpp/issues/28674); [PR #28707](https://github.com/ggml-org/llama.cpp/pull/28707); [server-context.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-context.cpp)). Worse, builds before mid-November reused cached KV computed under a different adapter, which silently produced a hybrid of the two models' output. That was issue #26207, also closed as stale; the actual fixes were PRs #30367 and #32434, merged on 15 and 17 November 2026 ([#26207](https://github.com/ggml-org/llama.cpp/issues/26207); [PR #30367](https://github.com/ggml-org/llama.cpp/pull/30367); [PR #32434](https://github.com/ggml-org/llama.cpp/pull/32434)). The #28674 reporter also found that launching with `--lora-scaled A:0.0,B:0.0` reproduced the no-adapter baseline on all 47 test prompts across two repeats ([#28674](https://github.com/ggml-org/llama.cpp/issues/28674)).

The safe protocol is therefore:
1. **Pin a build from after 18 November 2026.** v1.1.1 (released 4 December) should include the cache fixes, though this research did not confirm exact build numbers ([v1.1.1 release](https://github.com/ggml-org/llama.cpp/releases/tag/v1.1.1)).
2. **Launch with the adapter at scale 0.0.**
3. **Send an explicit id/scale pair on every request,** including scale 0 for "original".
4. **Keep a regression test** that asserts byte-identical output at scale 0 against a server with no adapter loaded.

The per-request field is documented for `/completion`, and the README states generally that the OpenAI-style endpoints support it too. This research did not verify the chat-completions parsing in code. An open PR to apply request LoRAs on one more endpoint shows that coverage is still being filled in ([PR #33834](https://github.com/ggml-org/llama.cpp/pull/33834)).

The cost that matters is not loading but reprocessing the prompt (re-prefill). On current master, if a request's LoRA config differs from the one that built a slot's KV state, the server clears that slot's prompt cache. Host-RAM cache entries are keyed by LoRA config. Only switches into "activated" LoRAs (aLoRA) keep the cache ([server-context.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-context.cpp); [server-slot-sched.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-slot-sched.cpp)). This behavior is correct, because KV computed by one model is invalid for another. The cost is therefore inherent: the first request after a toggle reprocesses the entire conversation.

Prompt-processing (prefill) speed sets the clock. One test ran Qwen3.6-35B-A3B on a GTX 1650 4 GB with 32 GB of RAM, and on an RTX 3060 12 GB in the same machine ([InsiderLLM GTX 1650 test](https://insiderllm.com/guides/qwen3-6-35b-a3b-gtx-1650-4gb-vs-rtx-3060/)):

| GPU | Measured prefill | 1,000-token system prompt | 10,000-token agent context |
|---|---|---|---|
| GTX 1650 4 GB | about **65 tokens/s** | about 15 s | about **2.5 minutes** |
| RTX 3060 12 GB | about 365 tokens/s | about 3 s | about 27 s |

A one-second toggle is therefore real in only two cases. One is at task boundaries, where a new context must be prefilled anyway; that is why a per-task toggle is cheap. The other is when a warm state for the target mode already exists.

llama-server supports keeping a warm state per mode. With two slots (`-np 2`), each mode keeps its own KV, and the slot scheduler already avoids slots built under a different config. Alternating modes then costs only the tokens added since that mode last ran. `--cache-ram`, 8,192 MiB by default, can also restore evicted states from host memory ([server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md); [server-slot-sched.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-slot-sched.cpp)). The second state is cheap on hybrid models. Qwen3.6-35B-A3B uses full attention in only 10 of its 40 layers, with 2 KV heads of dimension 256 ([Qwen3.6-35B-A3B card](https://huggingface.co/Qwen/Qwen3.6-35B-A3B)). That works out to roughly 20 KB of f16 KV per token, or about 0.6 GB for a 32K-token slot, plus a fixed recurrent state. Packaging the adapter as an aLoRA would keep the cache when switching ablation on, but nobody has tested what aLoRA's "applies only to later tokens" behavior means for abliteration ([PR #15327](https://github.com/ggml-org/llama.cpp/pull/15327)).

Several caveats remain:
- **A strength slider should snap to a few values.** Every distinct scale counts as a distinct config for caching and batching.
- **Requests in different modes are never batched together** ([server-common.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/server-common.cpp)).
- **The cache path is still settling.** Open items cover restoring a saved prompt when the LoRA differs and keeping LoRA scales in saved slots ([#32123](https://github.com/ggml-org/llama.cpp/issues/32123); [PR #33265](https://github.com/ggml-org/llama.cpp/pull/33265)).
- **Decode overhead is unmeasured.** No one has measured how much a rank-1 LoRA slows token generation on CUDA or Vulkan. The extra arithmetic is negligible, but each adapted tensor adds about four graph operations, and `llama-batched-bench` does not yet apply LoRAs ([PR #30964](https://github.com/ggml-org/llama.cpp/pull/30964)).

No other mechanism or engine matches this today. llama.cpp's control vectors are additive (x ← x + v), and llama-server only sets them at launch. Two PRs that would change this are open: hot-swapping (#24740) and a per-request `control_vector_scale` (#33268). Two December 2026 PRs would have added true inference-time projection, `x ← x − dose·(x·r̂)·r̂`; both were closed unmerged ([PR #24740](https://github.com/ggml-org/llama.cpp/pull/24740); [PR #33268](https://github.com/ggml-org/llama.cpp/pull/33268); [PR #34010](https://github.com/ggml-org/llama.cpp/pull/34010); [PR #34305](https://github.com/ggml-org/llama.cpp/pull/34305)). Additive vectors are also the wrong tool for removing a direction. An open issue measured their effect compounding through the KV cache: KL rose from 0.329 to 0.567 as the steered history grew from 1 to 128 tokens ([#32341](https://github.com/ggml-org/llama.cpp/issues/32341)). A rank-1 weight edit, by contrast, behaves exactly like a genuinely abliterated model and does not compound.

Among other engines, only mistral.rs offers comparable per-request adapter selection, with runtime loading on GGUF bases and Windows install instructions. Its limits:
- It selects adapters by alias and has no per-request scale.
- It requires PEFT safetensors adapters.
- It excludes several architectures, including Llama, from GGUF adapters.
- Its runtime endpoints have no built-in authentication.

([mistral.rs LoRA docs](https://docs.mistralrs.dev/guides/customize/lora-adapters/); [mistral.rs README](https://github.com/EricLBuehler/mistral.rs/blob/master/README.md))

| Engine | Per-request adapter choice | Per-request strength | Load adapters without model reload | Notes |
|---|---|---|---|---|
| llama.cpp llama-server | Yes (`lora` id list) | Yes (any float) | Startup-loaded; the C API can load at runtime | "Off" bugs (#28674); any scale change clears slot KV |
| mistral.rs | Yes (alias) | No | Yes (endpoints have no built-in auth) | PEFT safetensors; some GGUF architectures excluded |
| vLLM | Yes (model name) | No | Yes (env-gated endpoints) | Rank 1 allowed; no native Windows |
| SGLang | Yes | No | Yes (admin key required) | Windows status unverified |
| Ollama | No (fixed per model) | No | No | Hot-swap PR closed unmerged |
| KoboldCpp | No (one text LoRA) | No (load-time multiplier) | No | |
| ExLlamaV2 / TabbyAPI | Global only | No (folded into weights at load) | Reload | |
| colibri | No LoRA support documented | — | — | |

Sources for the table: vLLM selects adapters by name, allows `max_lora_rank` of 1 and does not support Windows natively ([vLLM LoRA docs](https://github.com/vllm-project/vllm/blob/main/docs/features/lora.md); [vLLM LoRA config](https://github.com/vllm-project/vllm/blob/main/vllm/config/lora.py); [vLLM install docs](https://github.com/vllm-project/vllm/blob/main/docs/getting_started/installation/gpu.md)). SGLang's admin endpoints require a key ([SGLang LoRA docs](https://docs.sglang.io/advanced_features/lora.html)). Ollama's hot-swap request has been open since March 2025 and its hot-swap PR closed unmerged ([#9548](https://github.com/ollama/ollama/issues/9548); [PR #14032](https://github.com/ollama/ollama/pull/14032)). KoboldCpp uses only the first text LoRA ([koboldcpp.py](https://github.com/LostRuins/koboldcpp/blob/concedo/koboldcpp.py)). ExLlamaV2 multiplies the scaling into `lora_B` at load ([exllamav2 lora.py](https://github.com/turboderp-org/exllamav2/blob/master/exllamav2/lora.py)). colibri's docs mention no adapters ([colibri](https://github.com/JustVugg/colibri)). The leading runtime-steering framework, EasySteer, is a fork of vLLM and therefore Linux-oriented ([EasySteer](https://github.com/ZJU-REAL/EasySteer)).

## Environment containment must replace the refusals you remove

### Frontier models already fail at the model layer

An abliterated coding agent flips the usual security assumption. Vendors treat model-level refusal as one probabilistic defense among several; this platform deliberately weakens it. Even without abliteration, that layer fails. Anthropic reports these results ([Anthropic, How we contain Claude](https://anthropic.com/engineering/how-we-contain-claude)):
- Claude Opus 4.7 held single-attempt prompt-injection success to about 0.1%, but 5–6% after 100 adaptive attempts.
- In red-team retries, a phishing-style prompt led Claude to exfiltrate credentials in **24 of 25** attempts.
- In that case, egress and filesystem controls were the only defenses that held.

Anthropic's guidance is to "put containment at the environment layer first" and to treat an allowlisted domain as a capability grant (same source). This research found no measurement of prompt-injection success against abliterated models, so the platform should assume it is worse.

The documented attacks on coding agents are concrete and repeatable:
- **DNS exfiltration through auto-approved commands.** CVE-2025-55284 used `ping`, `nslookup`, `dig` and `host` to leak secrets through DNS queries ([Embrace The Red](https://embracethered.com/blog/posts/2025/claude-code-exfiltration-via-dns-requests); [NVD](https://nvd.nist.gov/vuln/detail/CVE-2025-55284)).
- **Repository config running before the trust prompt.** Check Point showed repo config running commands and redirecting the API key via `ANTHROPIC_BASE_URL` before the user approved the workspace (CVE-2025-59536, CVE-2026-21852) ([Check Point Research](https://research.checkpoint.com/2026/rce-and-api-token-exfiltration-through-claude-code-project-files-cve-2025-59536/)).
- **Malicious packages driving installed AI CLIs.** The s1ngularity compromise of Nx used a postinstall script to run AI CLIs with their permission-bypass flags to hunt for secrets; 2,349 secrets were exposed ([Snyk](https://snyk.io/blog/weaponizing-ai-coding-agents-for-malware-in-the-nx-malicious-package); [The Register](https://www.theregister.com/2025/08/27/nx_npm_supply_chain_attack/)).
- **Exfiltration through an allowlisted domain.** In one disclosure, files were uploaded to an attacker's account through the allowlisted api.anthropic.com ([Anthropic](https://anthropic.com/engineering/how-we-contain-claude)).
- **Image-proxy exfiltration.** GitHub Copilot Chat leaked code through image URLs routed via GitHub's Camo proxy ([The Register](https://www.theregister.com/2025/10/09/github_copilot_chat_vulnerability/)).

OWASP's Top 10 for Agentic Applications (December 2025) supplies the taxonomy ([OWASP](https://genai.owasp.org/2025/12/09/owasp-top-10-for-agentic-applications-the-benchmark-for-agentic-security-in-the-age-of-autonomous-ai/)).

The toggle itself adds two platform-specific requirements. First, the policy engine should tighten automatically whenever a request runs with abliteration on. Second, sandboxed child processes must not be able to reach llama-server's port, where the documented `POST /lora-adapters` endpoint changes the global adapter scales ([server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)). Sending an explicit scale on every request blunts tampering through that endpoint. It does not stop injected code from using the uncensored model directly.

On macOS and Linux, the strongest reusable core is Anthropic's **sandbox-runtime (srt)**, Apache-2.0 and labelled a "Beta Research Preview" ([srt README](https://github.com/anthropic-experimental/sandbox-runtime)). On Linux it runs bubblewrap with the network namespace removed, so all outbound traffic must pass through host-side HTTP and SOCKS5 proxies, reached via Unix sockets mounted into the sandbox. On macOS a generated Seatbelt profile allows connections only to the proxy's localhost port. It can be used as a library and provides most of the plumbing a Burp-like layer needs (same source):
- An ask callback in which only `true` allows.
- A violation store whose output is "intended for model consumption".
- Resolved-address checks that drop loopback, link-local and cloud-metadata targets.
- Experimental TLS termination with credential masking.
- A standalone `srt proxy` mode with an external decider.

OpenAI's **Codex** (Apache-2.0) supplies the other half. Its sandbox "applies to spawned commands, not just to built-in file operations" ([Codex sandboxing docs](https://learn.chatgpt.com/docs/sandboxing)). Its `codex-network-proxy` is a Rust proxy built around an allowlist ([codex-network-proxy README](https://github.com/openai/codex/blob/main/codex-rs/network-proxy/README.md)):
- Nothing passes without an allow entry, and deny rules win.
- Hostnames that resolve to private IPs stay blocked.
- A `limited` mode uses TLS interception to admit only GET, HEAD and OPTIONS.
- Placeholder credentials are swapped for real ones at the proxy, so real tokens never enter the sandbox.

Embeddable interception (MITM) engines are permissively licensed too: mitmproxy (MIT) with its mitmweb UI, hudsucker (Rust, MIT/Apache-2.0) and goproxy (BSD-3-Clause) ([mitmproxy](https://github.com/mitmproxy/mitmproxy); [hudsucker](https://github.com/omjadas/hudsucker); [goproxy](https://github.com/elazarl/goproxy)). A proxy on its own only works if programs cooperate:
- Node honors proxy environment variables only with `NODE_USE_ENV_PROXY=1`, on Node 22.21+ or 24.5+.
- Go always bypasses the proxy for loopback.
- Raw sockets ignore it entirely.

A proxy becomes mandatory only when the operating system blocks every other route ([Node.js docs](https://nodejs.org/en/learn/http/enterprise-network-configuration); [codex-network-proxy README](https://github.com/openai/codex/blob/main/codex-rs/network-proxy/README.md)).

### Windows has a recipe, not yet a security boundary

Windows has no equivalent of bubblewrap or Seatbelt for open-ended developer tools. The two serious implementations converged on one recipe: **a dedicated local user, a write-restricted token, ACLs on the workspace, and an outbound-traffic block keyed to that user, with admin rights needed once at setup**.

Codex's elevated mode runs commands as dedicated `CodexSandboxOffline` and `CodexSandboxOnline` users, with Windows Firewall rules that block all outbound traffic for the offline user. OpenAI chose this after rejecting three alternatives: AppContainer, as too narrow for shells and build tools; Windows Sandbox, because it is unavailable on Home editions; and integrity-level relabelling, as too broad. Codex's unelevated fallback admits that its "network protection is weak" ([OpenAI, Codex Windows sandbox](https://openai.com/index/building-codex-windows-sandbox/)).

srt's native **Windows alpha** uses a `srt-sandbox` account, a write-restricted token and a WFP (Windows Filtering Platform) filter on that account's security ID, installed with a single UAC prompt. Its own README documents several gaps ([srt README](https://github.com/anthropic-experimental/sandbox-runtime)):
- A process that impersonates an anonymous token bypasses the network block.
- `getaddrinfo()` is serviced by the Windows DNS Client (Dnscache) service, so **DNS resolution succeeds even when connect() is blocked**.
- A sandboxed command has read and written the machine's own SMB shares.
- Tools that use the Windows TLS stack (Schannel), such as `curl.exe`, `Invoke-WebRequest`, .NET `HttpClient` and winget, "cannot complete HTTPS handshakes inside the sandbox", with "no workaround".

The README advises treating the filter "as stopping commands that connect directly, not code written to defeat it". The DNS gap reopens exactly the CVE-2025-55284 exfiltration class. This research found no shipped control for it beyond detection through Sysmon's per-process DNS-query events ([Sysmon events](https://learn.microsoft.com/en-us/windows/security/operating-system-security/sysmon/sysmon-events)). Claude Code itself still runs commands **unsandboxed on native Windows** and points users to WSL2 ([Claude Code sandboxing docs](https://code.claude.com/docs/en/sandboxing)).

Microsoft's **Execution Containers (MXC)**, generally available since 7 October 2026, are the most strategic new option. They apply one JSON policy across several container types: AppContainer process containers on Windows (Seatbelt on macOS, bubblewrap on Linux), session containers, WSL containers and experimental MicroVMs. Three modes, Enforcement, Learning and Permissive, produce JSON activity reports that map naturally onto an observe-ask-enforce workflow ([Windows Developer Blog](https://blogs.windows.com/windowsdeveloper/2026/10/07/microsoft-execution-containers-policy-driven-containment-for-ai-agents/)). Codex, GitHub Copilot, LM Studio and Unsloth already integrate MXC, and it ships Rust, .NET and Node SDKs (same source; [MXC README](https://raw.githubusercontent.com/microsoft/mxc/main/README.md)).

Its caveats matter for a privacy-sensitive local product ([MXC README](https://raw.githubusercontent.com/microsoft/mxc/main/README.md); [Origin HQ analysis](https://www.originhq.com/research/mxc-execution-containers-internals)):
- Activity reports exist only for Windows process containers.
- An `--audit` flag "turns off all sandbox security".
- Eligible builds send four Required telemetry events that administrative policy cannot block.
- A June 2026 analysis, written before general availability, found that proxy filtering depended on programs cooperating, and the README at that time warned that "no MXC profiles should be treated as security boundaries currently".
- The license was not confirmed from the repository.

Two Windows facts constrain the whole design. Adding WFP filters requires Administrators or Network Configuration Operators rights. And processes created through WMI's `Win32_Process.Create` are not part of their parent's job object, so they escape its lifetime and limit controls ([WFP access control](https://learn.microsoft.com/en-us/windows/win32/fwp/access-control); [Job Objects](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects)).

The table below condenses which layer can stop what.

| Layer | Blocks before side effects | Covers spawned children | Windows reality | Main blind spots |
|---|---|---|---|---|
| Harness permission rules and hooks | Yes, by tool name and arguments | No; command parsing is best-effort | Platform-neutral | `eval`, scripts, package lifecycle hooks |
| OS sandbox (user/token/ACL or AppContainer) | Yes, at the system-call level | Yes | Admin once at setup; srt-win is alpha; MXC is GA | DNS via Dnscache, token impersonation, WMI-spawned processes, SMB/WSL |
| Egress proxy behind an OS-level block | Yes, per host; per method and path with TLS termination | Yes, if the OS enforces it | WFP or firewall rule per user needs admin | Exfiltration via allowlisted domains, domain fronting, DNS tunnelling, Schannel and pinned clients |
| Observation (ETW, Sysmon, MXC reports) | No | Yes | Admin or Performance Log Users; 1–3 s lag | Detection only |
| Model-layer classifiers | Probabilistically | No | Platform-neutral | Weaker still with an abliterated model |

### Ask at connections, log everything else

The binding constraint on a Burp-style layer is human attention, not plumbing. Anthropic found that users approved about **93%** of permission prompts, and that sandboxing cut the number of prompts by 84%. Its classifier-based auto mode catches about 83% of overeager actions while blocking about 0.4% of benign commands ([Anthropic](https://anthropic.com/engineering/how-we-contain-claude)). OWASP lists "human-agent trust exploitation", where polished explanations win approval for harmful actions, as risk ASI09 ([OWASP](https://genai.owasp.org/2025/12/09/owasp-top-10-for-agentic-applications-the-benchmark-for-agentic-security-in-the-age-of-autonomous-ai/)). This research found no published figures for how long agents can wait on a per-request approval. Real-time ETW events arrive 1–3 s late, which suits a history view but not blocking ([TraceEvent blog](https://learn.microsoft.com/sv-se/archive/blogs/vancem/using-traceevent-to-mine-information-in-os-registered-etw-providers)).

The workable design has three parts:
1. **Ask a human only at connection granularity.** That means first contact with a new host, or a new method or path class on a sensitive host, such as `git push` to github.com.
2. **Decide everything else automatically by policy.**
3. **Record all traffic with process attribution,** so each connection can be traced to the agent action that caused it.

No coding agent ships a full Burp-style history today. Agents expose decisions and violations, and Codex's proxy deliberately does not log full URLs, paths or queries ([codex-network-proxy README](https://github.com/openai/codex/blob/main/codex-rs/network-proxy/README.md)). The components for one exist:
- mitmweb's flow UI.
- srt's per-command violation store and attribution IDs.
- MXC activity reports.
- Pipelock's "mediator-signed action receipts", whose maturity is unverified ([Pipelock](https://github.com/pipelab-org/pipelock)).

Classifiers belong in the loop as advisory signals that raise an "ask", never as the gate. Meta's LlamaFirewall, for example, cut attack success on the AgentDojo benchmark from 17.6% to 1.7% ([arXiv 2505.03574](https://arxiv.org/abs/2505.03574)).

## A 4 GB laptop runs 35B MoE coders, but prefill and RAM decide

llama.cpp is the most practical engine for models larger than VRAM on a Windows laptop, and its planning features now do much of onboarding's work. Automatic fitting (`--fit`) came from PR #16653, merged in December 2025, and is now **on by default**. It adjusts any arguments the user did not set so the model fits in free device memory, keeping a 1,024 MiB margin per device. `llama-fit-params` prints the equivalent command line. In its README example, a model projected to use 61,807 MiB against 24,077 MiB free was fitted in about 1.15 s, by trimming the context to 4,096 tokens and moving the expert tensors of blocks 14–47 to the CPU ([fit-params README](https://github.com/ggml-org/llama.cpp/blob/master/tools/fit-params/README.md); [PR #16653](https://github.com/ggml-org/llama.cpp/pull/16653)). That example exposes a trap for agents. By default, `--fit-ctx` lets fitting shrink the context down to a 4,096-token floor, so the app must set it to the agent's minimum useful context ([server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)).

For MoE models, llama.cpp offers `--cpu-moe`, `--n-cpu-moe N` and tensor overrides. Since October–November 2026 it also has a VRAM cache for frequently used experts. In one third-party test on an RTX 3060 12 GB, that cache raised decode speed from 37.5 to 55.7 tokens/s (1.48×), although the tuning script crashed with a CUDA out-of-memory error on first use ([InsiderLLM MoE cache test](https://insiderllm.com/guides/llama-cpp-moe-cache-rtx-3060/)). llama.cpp now ships semver releases alongside several numbered builds a day. v1.0.0, on 13 November 2026, added a host-memory MoE expert cache and hardened llama-server against SSRF, CORS and DNS-rebinding attacks. v1.1.1 followed on 4 December ([v1.0.0 release](https://github.com/ggml-org/llama.cpp/releases/tag/v1.0.0); [releases](https://github.com/ggml-org/llama.cpp/releases)).

The closest measurement to a 4 GB laptop is the GTX 1650 test (3,714 MiB usable VRAM, an i7-7700 and 31 GB of DDR4). It ran Qwen3.6-35B-A3B at Q4_K_M, a 22.1 GB file, at about **20 tokens/s decode and 65 tokens/s prefill**. All experts were on the CPU, peak VRAM was 2.7 GB, and there were no disk reads because the whole model sat in RAM ([InsiderLLM GTX 1650 test](https://insiderllm.com/guides/qwen3-6-35b-a3b-gtx-1650-4gb-vs-rtx-3060/)). That test ran on Linux; Windows numbers under the WDDM driver model are unmeasured.

A laptop with 16 GB of RAM cannot hold that file. It would have to page experts from SSD at an unmeasured cost, and a reference laptop with only about 16 GB of free disk cannot even store it. Realistic defaults are:
- **A Q3-class 30B-A3B model.** colibri lists Qwen3-Coder-30B-A3B at UD-Q3_K_XL as needing 7 GB of RAM minimum and 15 GB recommended ([colibri README](https://github.com/JustVugg/colibri)).
- **gpt-oss-20b,** which OpenAI says runs "within 16GB of memory" ([gpt-oss-20b card](https://huggingface.co/openai/gpt-oss-20b)).

Prompt processing, not generation, decides whether an agent is usable on such machines. At 65 tokens/s, a 10,000-token prompt of system text and tool schemas takes about 2.5 minutes before the first output token. One study of agent delegation measured a median time-to-first-token of about 69 s when the prompt prefix was not cached, versus 2.8 s for requests that reused cached prefixes ([arXiv 2610.34241](https://arxiv.org/abs/2610.34241)).

KV-cache quantization saves memory, but its cost depends on the model. At q8_0, two Qwen models stayed below KL 0.04, while Gemma 4 26B-A4B reached 0.377. llama.cpp also warns that extreme KV quantization "can substantially degrade the model's tool calling performance" ([localbench](https://localbench.substack.com/p/kv-cache-quantization-benchmark); [function-calling docs](https://github.com/ggml-org/llama.cpp/blob/master/docs/function-calling.md)).

**colibri** (JustVugg/colibri, Apache-2.0) is the leading engine built for models larger than RAM. It is a pure-C MoE engine that keeps frequently used experts in VRAM, others in RAM, and streams the rest from NVMe, prefetching experts by predicting the router's next choices ([colibri README](https://github.com/JustVugg/colibri)). It moves fast: v2.0.0 shipped on 6 October and v2.4.0 on 6 December 2026, and since v2.1.0 it reads published GGUF files without reconversion. It ships ([colibri releases](https://github.com/JustVugg/colibri/releases); [colibri Windows guide](https://github.com/JustVugg/colibri/blob/main/docs/windows.md)):
- Native Windows archives: CPU and Vulkan, plus a CUDA DLL for compute capability 8.0 and newer, which covers RTX 30-, 40- and 50-series cards.
- OpenAI- and Anthropic-compatible endpoints with tool calling.
- `coli setup`, `plan`, `tune` and `doctor` commands that already implement hardware-aware recommendation.

Its own measurements are encouraging on desktops but not on laptops ([colibri README](https://github.com/JustVugg/colibri)):

| Setup | Model | Reported decode speed |
|---|---|---|
| CPU only, 61–64 GB RAM | Qwen3-Coder-30B-A3B at Q4 | 26–27.5 tokens/s |
| RTX 3070 8 GB | Qwen3.6-35B-A3B | 30 tokens/s |
| Iris Xe laptop | Qwen3.6-35B-A3B | about 2 tokens/s |
| Origin laptop, 25 GB RAM | GLM-5.2 (frontier model), cold | 0.05–0.1 tokens/s |

There is no measurement at 16 GB of RAM and 4 GB of VRAM, and no independent comparison against llama.cpp. The decisive limitation for this platform is that **colibri documents no LoRA, steering or activation hooks**. In addition, its GPU output can "drift from the CPU's by a word", its Windows engines are built with MinGW, and its launcher requires Python (same sources). Choosing colibri for oversized models therefore means giving up the runtime toggle for those models; llama.cpp is the only engine that can do both.

The recommendation layer can be assembled from permissively licensed parts, but it should end in a measurement:
- **llmfit** (MIT, Rust) detects CPU, RAM, GPUs and unified memory across CUDA, ROCm, oneAPI and Apple Silicon. It scores models on fit, speed, quality and context, exposes `recommend --json` and an HTTP `serve` mode, and installs via winget or scoop ([llmfit README](https://raw.githubusercontent.com/AlexsJones/llmfit/HEAD/README.md)). Its speeds are estimates from "hardware profiles and a model database, not by actually running models" ([Better Stack](https://betterstack.com/community/guides/ai/llmfit-llm/)).
- **gguf-parser-go** (MIT, Go) reads GGUF headers remotely from Hugging Face, ModelScope or Ollama without downloading the weights. It estimates RAM and VRAM for each number of offloaded layers, to within about 100 MiB ([gguf-parser-go](https://github.com/gpustack/gguf-parser-go)).
- **The Hugging Face API** exposes a GGUF's architecture, parameter count and context length through `expand[]=gguf`. The Hub's per-quant "Hardware compatibility" verdict has no documented API ([HF API example](https://huggingface.co/api/models/unsloth/Qwen3.6-35B-A3B-GGUF?expand[]=gguf&expand[]=siblings&expand[]=usedStorage); [HF hardware docs](https://huggingface.co/docs/hub/hardware)).

The authoritative planner is the bundled runtime's own `llama_params_fit`, confirmed by a short benchmark.

Hardware detection has one classic trap. WMI's `Win32_VideoController.AdapterRAM` is a 32-bit unsigned integer, so 8 GB and 11 GB cards both report 4,293,918,720 bytes ([Microsoft Learn](https://learn.microsoft.com/windows/win32/cimwin32prov/win32-videocontroller); [NVIDIA forum](https://forums.developer.nvidia.com/t/how-to-query-adapter-ram-for-cards-with-more-than-4-gb-c/69955)). The reliable sources are DXGI adapter enumeration with `QueryVideoMemoryInfo`, NVIDIA's NVML library (the hypomnesis crate uses both), and the runtime's own `--list-devices`. AMD integrated-GPU memory reported through HIP did not follow the firmware setting in colibri's testing ([hypomnesis](https://docs.rs/crate/hypomnesis/0.2.2); [colibri Windows guide](https://github.com/JustVugg/colibri/blob/main/docs/windows.md)).

| Model | License | Total / active params | Vendor SWE-bench Verified | Tool-call format | Practical tier | Abliteration evidence |
|---|---|---|---|---|---|---|
| Qwen3.6-35B-A3B | Apache-2.0 | 35B / 3B, hybrid attention | 73.4 | `qwen3_coder` (XML-style) | 8 GB VRAM + 32 GB RAM at Q4; 4 GB GPU only with ~32 GB RAM | heretic-gguf validated end-to-end |
| Qwen4-35B-A3B (Dec 2026) | Apache-2.0 | 35B / 3B | Not yet published | XML tool calls | Same class; 1M context | LoRA converter issue open (#33843) |
| Qwen3-Coder-30B-A3B | Not verified here | 30B / 3B | ~64 (third-party) | Qwen XML | Q3 on a 16 GB RAM laptop | None found |
| gpt-oss-20b | Apache-2.0 | 21B / 3.6B | 53.2 | Harmony (required) | "within 16GB of memory" | ARA reached 6/100 refusals (PR comment) |
| Devstral Small 2 24B | Apache-2.0 | 24B dense | 68.0 | `mistral` parser | Single RTX 4090 or 32 GB Mac | None found |

Sources for the table: [Qwen3.6-35B-A3B card](https://huggingface.co/Qwen/Qwen3.6-35B-A3B); [Digital Applied](https://www.digitalapplied.com/blog/best-open-weight-coding-models-self-host-hardware-match-2026); [colibri releases](https://github.com/JustVugg/colibri/releases); [gpt-oss-20b card](https://huggingface.co/openai/gpt-oss-20b); [Devstral Small 2 card](https://huggingface.co/mistralai/Devstral-Small-2-24B-Instruct-2512); [Heretic PR #211](https://github.com/p-e-w/heretic/pull/211). The SWE-bench scores are reported by the vendors on their own agent scaffolds.

Model choice also interacts with abliteration. llama.cpp's LoRA converter currently writes separate `attn_qkv` and `attn_gate` tensors for Qwen3.5- and Qwen4-family adapters, while the base GGUFs store them merged ([#33843](https://github.com/ggml-org/llama.cpp/issues/33843)). That breaks the path from Heretic's PEFT export to a GGUF adapter for exactly the family most worth running, and it likely includes the qwen35moe architecture that Qwen3.6-35B-A3B uses. For that family, the platform needs heretic-gguf or its own GGUF writer.

## Lean local harnesses beat forking fast-moving giants

**OpenCode** (MIT, 232k stars) is the most complete open harness and the strongest fork candidate on features, but its pace and weight work against this platform.
- **Pace and APIs.** It shipped v2.5.1 on 9 December 2026, after ten releases between 3 and 10 December. Version 2.0 (October 2026) turned it into one local service shared by the terminal UI, web UI, Electron desktop app and an in-process SDK. It broke the server and plugin APIs, and reportedly moved the runtime from Bun to Node ([OpenCode repo](https://github.com/anomalyco/opencode); [releases](https://github.com/anomalyco/opencode/releases); [migration doc](https://opencode.ai/v2/docs/migrate-v1/); [aiidelist](https://aiidelist.com/blog/opencode-2-0-release-code-mode-background-agents.md)).
- **Desktop shell.** The desktop app left Tauri in April 2026. WebKit rendered worse than Chromium on macOS and Linux, and the bundled CLI sidecar "impacted startup time, and occasionally just failed", including on Windows ([OpenCode Electron post](https://dev.to/brendonovich/moving-opencode-desktop-to-electron-4hip)).
- **Plugin hooks** ([server plugins](https://opencode.ai/docs/build/plugins/server/)). Version 2 exposes exactly the hooks a security layer wants:
  - a permission `evaluate` hook that returns allow, ask or deny;
  - `execute.before` and `execute.after` hooks on tool calls;
  - a `shell create.before` hook that can rewrite the environment;
  - raw `http.request` hooks on model traffic.
- **Permission engine.** It uses ordered rules where the last match wins, with a shell scanner that parses Bash, Zsh, sh and PowerShell ([permissions](https://opencode.ai/docs/permissions/)).
- **Toggle support.** Per-variant `body` merging could carry llama-server's `lora` field, giving "original" and "abliterated" variants of the same model. It waits up to five minutes for response headers by default, and that timeout can be raised or disabled, which matters for slow local prefill ([providers](https://opencode.ai/docs/providers/)).

The drawbacks are just as concrete. The default policy allows everything except reading `.env` files. In its own docs' words, "shell runs with the host user's filesystem, process, and network authority". Plugins run in-process with full privileges. And Ollama's integration guide says OpenCode needs **64K+ context**, far more than a 16 GB laptop can process quickly ([permissions](https://opencode.ai/docs/permissions/); [Ollama OpenCode page](https://docs.ollama.com/integrations/opencode)). Kilo's CLI, a company-maintained OpenCode fork, shows that forking works, as a full-time commitment ([Kilo README](https://raw.githubusercontent.com/Kilo-Org/kilocode/HEAD/README.md)).

**OpenAI Codex** (Apache-2.0, Rust, 138k stars) is the richest source of reusable security code but a poor base for llama.cpp. Its workspace contains ([codex-rs tree](https://github.com/openai/codex/tree/main/codex-rs); [Codex rules](https://developers.openai.com/codex/rules); [OpenAI, Unlocking the Codex harness](https://openai.com/index/unlocking-the-codex-harness/); [App Server docs](https://learn.chatgpt.com/docs/app-server)):
- the Windows sandbox crate;
- Starlark `execpolicy` rules, in which the most restrictive decision wins and compound commands are checked piece by piece;
- `apply-patch` and `process-hardening`;
- the **App Server**: a two-way JSON-RPC protocol over stdio with thread, turn and item primitives, approval requests initiated by the server, and generated TypeScript and JSON schemas. OpenAI calls it "the first-class integration method we maintain moving forward".

Three problems count against it as a base:
- **Responses API only.** Codex removed the Chat Completions wire API in early 2026 and now speaks only the Responses API. llama-server translates Responses requests into Chat Completions internally, and users report rejected tool payloads ([discussion #7782](https://github.com/openai/codex/discussions/7782); [dev.to](https://dev.to/creeta/codex-cli-dropped-chat-wire-opencodex-picks-up-the-routing-2emb); [simplified.guide](https://www.simplified.guide/codex/llama-cpp-model-use); [Unsloth issue](https://www.goodfirstissue.org/unslothai/unsloth/issues/5141)).
- **Hooks are not enforcement.** Its own docs call hooks "a useful guardrail, not a complete enforcement boundary" ([Codex hooks](https://learn.chatgpt.com/docs/hooks)).
- **No published libraries.** Its crates are not published as libraries, so reusing them means copying them in at a pinned commit and following Apache-2.0's notice rules.

Designs reported to work with small local models share three traits: a tiny, stable prompt; no hard dependence on native tool calling; and a plain OpenAI-compatible client. No controlled benchmark compares harnesses using small local models, though.
- **pi** (MIT) keeps its system prompt and tool definitions **under 1,000 tokens**, with four default tools. It offers a JSONL RPC mode and an extension hook that can block tool calls, and it runs in "full YOLO mode" by design. Its author measured single MCP servers costing 13.7k–18k tokens of tool descriptions ([Zechner blog](https://mariozechner.at/posts/2025-11-30-pi-coding-agent/); [pi README](https://unpkg.com/@mariozechner/pi-coding-agent/README.md)).
- **mini-swe-agent** (MIT) has no tool except bash and never uses the tool-calling API. Every action goes through one `subprocess.run`, a single choke point to intercept ([mini-swe-agent](https://github.com/SWE-agent/mini-swe-agent)).
- **Goose** (Apache-2.0, Rust, now under the Linux Foundation's Agentic AI Foundation) loads local models in-process "without a separate model server". It has an experimental tool shim for models without structured tool calling, and its desktop app talks to its backend over ACP (Agent Client Protocol). That makes it the closest existing product shape to this platform, though whether its built-in inference exposes LoRA scales was not established ([Goose repo](https://github.com/aaif-goose/goose); [Goose tool shim](https://raw.githubusercontent.com/aaif-goose/goose/main/documentation/docs/guides/tool-shim.md)).
- **Cline** (Apache-2.0) offers a compact prompt about 90% smaller for local models ([Cline LM Studio docs](https://docs.cline.bot/running-models-locally/lm-studio)).
- **Crush** is licensed FSL-1.1-MIT, which is not OSI-approved and bars competing commercial use for two years per version ([Crush README](https://raw.githubusercontent.com/charmbracelet/crush/main/README.md); [rywalker](https://rywalker.com/research/crush)).
- **Aider** has shipped only a patch release since August 2025 ([rywalker on Aider](https://rywalker.com/research/aider)).

The thin evidence on small models points the same way:
- **Native tool-call handlers beat the fallback.** llama.cpp's native handlers under `--jinja` outperform its "Generic" fallback, which "may consume more tokens", and tool calling needs a chat template the server recognizes ([function-calling docs](https://github.com/ggml-org/llama.cpp/blob/master/docs/function-calling.md)).
- **Formats differ by model family.** Qwen uses its XML-style `qwen3_coder`, gpt-oss requires harmony, and Devstral uses the `mistral` parser. A 2026 study found that models behind "a nominally compatible endpoint still differed in tool-call formatting, turn control". In that study a quantized Qwen3-Coder 30B-A3B worker passed 12/15 and 14/15 tasks, versus 15/15 for a frontier model ([arXiv 2610.34241](https://arxiv.org/abs/2610.34241)).
- **Rescue logic pays off.** In one seven-model practitioner test, a parser for JSON written in plain text recovered tool calls. A rule against repeating failed calls cut one qwen3:14b run from about 30,000 tokens and 10+ calls to 8,946 tokens and 3 calls ([kuroko1t](https://dev.to/kuroko1t/what-happens-when-local-llms-fail-at-tool-calling-testing-7-models-with-a-rust-coding-agent-cep)).
- **Edit format matters less for small models.** Search/replace is the best edit format for larger models, while small models "benefit little" from any format ([Diff-XYZ, arXiv 2510.12487](https://arxiv.org/abs/2510.12487)).
- **The prompt prefix must stay identical.** llama-server reuses only an unchanged prompt prefix, so the system prompt and tool schemas must be byte-for-byte identical across turns, with changing data placed after them ([Schmalbach](https://www.vincentschmalbach.com/why-llamacpp-reprocesses-the-whole-prompt-after-every-tool-call-and-how-to-keep-the-kv-cache-warm/)).

This evidence favors a lean Rust core linked directly into a Tauri 2 desktop app. Without a sidecar process, it avoids the failure that pushed OpenCode to Electron. A ratatui CLI would sit alongside it, and desktop and CLI would share one daemon and one policy choke point through a stdio or named-pipe JSON-RPC protocol modeled on Codex's App Server. Tauri's advantage is installer size more than memory. One Windows test measured installers of about 2.5 MB versus 85 MB, and idle RAM of about 80 MB versus 120 MB ([Levminer](https://dev.to/levminer/tauri-vs-electron-real-world-application-eah)). WebView2 is itself Chromium-based, so memory use is similar ([tauri #5889](https://github.com/tauri-apps/tauri/issues/5889)). The real memory budget is the model and its KV cache.

The core can reuse existing work:
- From Codex: the Windows sandbox, execpolicy and apply-patch crates, copied in.
- From pi: the prompt budget.
- From OpenCode: the action/resource/effect rule semantics and the PowerShell-aware scanner.
- From mini-swe-agent or Goose: text-based fallbacks for tool calls.

The strongest case for forking is time to market. OpenCode already ships desktop, CLI, permissions and hooks, and Goose already ships Rust, desktop, CLI and built-in llama.cpp inference. Either fork would still need the toggle protocol, the sandbox and a much smaller prompt. OpenCode's weekly breaking changes make it the more expensive fork over a multi-year product.

## No project combines the five; integration risk dominates

This research found no project that combines in-app abliteration, a runtime toggle, a coding harness and a containment layer. The closest works each cover one slice:

| Slice | Closest existing work |
|---|---|
| GGUF-native rank-1 adapter creation | heretic-gguf |
| A shipped example of the toggle artifact | AtomicChat's rank-1 uncensoring adapter |
| Reversible adapters and runtime hooks | abliterix |
| Runtime steering on Linux | EasySteer, an EMNLP 2026 demo built on vLLM ([EasySteer](https://github.com/ZJU-REAL/EasySteer)) |
| A hosted equivalent | Oathbreaker's paid API |
| Sandbox plus proxy | srt and Codex |
| Policy-driven Windows containment | MXC |
| Hardware-aware setup | colibri and llmfit |
| Desktop-plus-CLI harness | Goose and OpenCode |

The table below maps each feature to its best current base and separates what is proven from what is not.

| Feature | Best current base (license, status) | Proven | Uncertain or unverified | Largest risk |
|---|---|---|---|---|
| 1. In-app abliteration | Heretic 2.1.0 pinned or Oathburn rc (AGPL); heretic-gguf (AGPL, 1 commit, Linux) | Exact rank-1 LoRA code path and LoRA-only export; GGUF-native rank-1 adapters on Qwen3.6-35B-A3B; one direction still works on many 2026 models | Oathburn's adapter export and Windows support; heretic-gguf on Windows and dense models; PEFT-to-GGUF conversion for Qwen3.5/4 (#33843); abliteration on 4–8 GB GPUs | Abliterating target-class models takes 24–96 GiB of VRAM; AGPL; upstream archived |
| 2. ~1 s toggle | llama-server per-request `lora` field | Per-request scale; scale 0 adds no graph operations; `--lora-scaled …:0.0` reproduces the baseline exactly | Rank-1 decode overhead; chat-endpoint parsing in code; the "off" fix (#28707) unmerged; bias and embedding coverage; aLoRA semantics | Any switch clears KV, so latency equals re-prefill (minutes on 4 GB laptops) |
| 3. Protection layer | srt (Apache-2.0, beta); Codex sandbox and proxy (Apache-2.0); MXC (GA); mitmproxy (MIT) | Mandatory-proxy sandboxes on Linux and macOS; the dedicated-user recipe on Windows | srt-win alpha bypasses; MXC's boundary strength and license; client timeouts while a connection waits for approval | DNS exfiltration and token impersonation on Windows, with a model that complies |
| 4. Onboarding and offload | llama.cpp `--fit`, `-ncmoe`, MoE cache; llmfit and gguf-parser-go (MIT); colibri (Apache-2.0) | A 35B-A3B model at ~20 tok/s on a 4 GB GPU with 32 GB RAM | 16 GB-RAM laptops; Windows WDDM overhead; independent colibri benchmarks | Agent latency bound by prefill; colibri lacks LoRA |
| 5. Harness | Lean Rust core plus copied Codex crates; ideas from pi, Goose and OpenCode | Prompts under 1k tokens; native tool-call handlers; prefix caching | Benchmarks comparing harnesses on small models; gains from constrained decoding | Tool-call formats that differ across model families |

Ranked by how likely each is to break the product's defining promises, these are the largest technical risks.

**1. The toggle's latency depends on KV state, not on the adapter.** Correct output requires discarding KV computed under the other mode, so on the target laptops a mid-session switch costs seconds to minutes. The design answer is to toggle at task boundaries by default, which the per-task requirement already allows, and to keep a warm slot for each mode when per-request switching matters.

**2. The machines that run the models cannot create the adapters.** Hardware that can run a 35B-A3B coder cannot currently abliterate it with any published tool. The maintained tools are AGPL, and upstream is frozen. The platform therefore needs one of two approaches:
- A clean-room pipeline that runs only inference, built on llama.cpp's layer-capture API.
- Adapters for exact GGUF files computed once on large hardware and then distributed. Heretic's `reproduce.json` manifests already work this way for full models ([Heretic repo](https://github.com/p-e-w/heretic)).

**3. llama.cpp's LoRA plumbing is fragile.** All of these LoRA problems were open or newly fixed during 2026:
- the "off" bug;
- the earlier silent KV contamination;
- the HIP rank-1 crash;
- a converter that silently skipped an `lm_head` target in one report and now mishandles the Qwen3.5/Qwen4 layout;
- rsLoRA scaling being ignored during conversion;
- draft models used for speculative decoding not receiving adapters.

Sources: [#9065](https://github.com/ggml-org/llama.cpp/issues/9065); [#33843](https://github.com/ggml-org/llama.cpp/issues/33843); [#31879](https://github.com/ggml-org/llama.cpp/issues/31879); [PR #30590](https://github.com/ggml-org/llama.cpp/pull/30590). Because the project publishes several builds a day, the platform must pin builds and own a LoRA regression suite.

**4. Windows containment stops direct connections, not determined code.** It now has to contain a model that no longer refuses. Until the DNS and impersonation gaps close, the honest posture is to treat it as a guardrail rather than a boundary, to default to failing closed, and to offer WSL2 or MXC as stronger options.

**5. Capability drift.** Some abliterations cost 18–34 benchmark points, some newer models keep up to 37 points more refusal after removal, and defenses are emerging at training time. Every adapter therefore needs an evaluation gate rather than trust.

## Conclusion

The research changes the question. "Can a rank-1 LoRA toggle abliteration?" is answered: yes, exactly, in stock llama-server. The real question is who manages the KV state. That one resource governs three features at once: the toggle invalidates it, the harness's prompt size sets the cost of rebuilding it, and a 4 GB laptop rebuilds it at about 65 tokens/s. A platform that treats KV state as its primary resource keeps most of the "one-second" experience that a naive per-request design loses. That means a warm slot per mode, prompt prefixes under 2k tokens that never change, host-RAM caches, and toggles scheduled at task boundaries. The second shift is that abliteration and containment are one feature, not two. Because the platform knows on every request whether the model's refusals are intact, it can tie policy strictness to the mode, with stricter egress and more approval prompts whenever abliteration is on. It must also keep the toggle's own control plane, the inference port and its adapter endpoints, out of reach of sandboxed processes.

The pieces for this platform matured only recently: llama.cpp's semver line and LoRA cache isolation in November 2026, MXC's general availability in October, colibri 2.x between October and December, and Heretic's LoRA export during 2026. Heretic's upstream was archived the same month. Five things are worth watching:
1. The merge of PR #28707 and a fix for #33843.
2. Oathburn's first stable release, and any statement it makes on Windows or adapter export.
3. A Windows port of heretic-gguf, or a permissively licensed equivalent.
4. Fixes for srt-win's DNS and token-impersonation gaps.
5. Confirmation of MXC's license and its security-boundary claims.

A permissively licensed, GGUF-native abliteration pipeline that needs only inference would remove the project's largest single dependency risk.
