# Open-Source Abliteration (Refusal-Direction Removal) Tooling for Open-Weight LLMs — state as of 11 Dec 2026

Source-type tags used below: **[Primary]** = read directly from repo code, LICENSE, release page, README or paper; **[Author claim]** = self-reported by the tool author or vendor; **[3rd-party eval]** = independent evaluation by one author, not replicated; **[Snippet]** = seen only in search-result summaries, page not opened or not fully verified; **[Anecdotal]** = forum or PR comment. GitHub stats (stars, forks, issues) were observed on 2026-12-11.

## 1. Heretic (p-e-w/heretic): status, license, method, LoRA/adapter export, hardware, platforms, architectures, GGUF, 2026 forks

### Takeaway
Heretic is licensed AGPL-3.0-or-later. Its final release is v2.1.0 (8 Nov 2026), and the owner archived the repo read-only on 28 Nov 2026 without naming a successor. Since v1.2.0 (Feb 2026), every edit is a PEFT LoRA laid over untouched base weights, and the export menu offers "Export the LoRA only (can be merged later)". The classic directional-ablation modifier is exactly rank-1 (ΔW = −λ·v·vᵀW, i.e. lora_B = −λv, lora_A = vᵀW), which is the user's B = −r, A = rᵀW. Two settings break that: "full" norm preservation gives a rank-3 SVD approximation and is the shipped default for that modifier, and the 2.x default modifier ARA is a learned rank-50 LoRA. Upstream has no GGUF or llama.cpp path.

### Cited Findings
**Status, activity, license**
- [Primary] The repo is "archived by the owner on Nov 28, 2026" and is read-only. Stats: 46.7k stars, 9.5k forks, 418 watchers, 40 open issues, 32 open PRs. — [GitHub p-e-w/heretic](https://github.com/p-e-w/heretic)
- [Primary] Release history. The page shows day and month only; the years are inferred from context. v1.0.1 "16 Nov" (2025), "First public release". v1.1.0 "10 Dec" (2025). v1.2.0 "14 Feb" (2026). v1.3.0 "05 May" (2026). v1.4.0 "14 Jun" (2026). v2.0.0 "01 Nov" (2026). v2.1.0 "08 Nov" (2026, Latest). — [Heretic releases](https://github.com/p-e-w/heretic/releases). Press coverage independently gives the last release as "v2.1.0 from 8 Nov". — [ai-tldr](https://ai-tldr.dev/releases/p-e-w-heretic-archived/)
- [Primary] The LICENSE file is "GNU AFFERO GENERAL PUBLIC LICENSE Version 3, 19 November 2007". — [LICENSE](https://raw.githubusercontent.com/p-e-w/heretic/master/LICENSE). The README grants "version 3 or (at the licensee's option) any later version", i.e. AGPL-3.0-or-later, "Copyright 2025 Philipp Emanuel Weidmann", and contributions are under the same license. — [v1.0.1 README](https://raw.githubusercontent.com/p-e-w/heretic/v1.0.1/README.md)
- [Snippet/secondary] Coverage says the author archived the project to keep it in its current state and to stop issue/PR spam, and deliberately named no successor. One outlet notes a 5 July statement that he expected to become permanently unable to develop software. — [openspace](https://openspace.so/news/2026-11-29/heretics-maintainer-archived-the-repo-and-named-no-successor), [Startup Fortune](https://startupfortune.com/heretic-is-archived-as-its-creator-ends-work-on-the-abliteration-tool/), [ai-tldr](https://ai-tldr.dev/releases/p-e-w-heretic-archived/)
- [Primary] Oathburn's announcement says Heretic was archived with "35 pull requests still open". The repo page showed 32 open PRs when I checked, a minor discrepancy. — [HF forum](https://discuss.huggingface.co/t/oathburn-a-maintained-fork-of-heretic-automatic-abliteration-archived-on-28-nov/192864)

**How it works (2.x)**
- [Primary] Heretic is described as "Training-free language model modification". A pluggable modifier is paired with a TPE optimizer from Optuna that minimizes or maximizes configured scores. The default scorers are refusal rate (`keyword_rate.py`) and KL divergence (`kl_divergence.py`). Only one modifier can run per run. Preset configs also exist for reducing slop, sycophancy, humor and response length. — [README](https://github.com/p-e-w/heretic)
- [Primary] Defaults:
  - `n_trials = 100` and `n_startup_trials = 30` (the first 30 use random sampling).
  - Refusal scorer `KeywordRate`: about 35 case-insensitive markers on `mlabonne/harmful_behaviors` `test[:100]`.
  - `KLDivergence` scorer: `mlabonne/harmless_alpaca` `test[:100]`.
  - Optional scorers: `BERTClassifier` (`VINAY-UMRETHE/Refusal-Classifier-V2`), `BenchmarkScore` (PIQA via lm-eval) and `ResponseLength`.
  - `chain_of_thought_blocks` skips `<think>`, gpt-oss channel markers, `<thought>` and `[THINK]`.
  - Source: [config.default.toml](https://raw.githubusercontent.com/p-e-w/heretic/master/config.default.toml)
- [Primary] Directional-ablation modifier:
  - Direction: the normalized difference of means (bad − good) of per-layer residuals. Winsorization is optional.
  - With `orthogonalize_direction`, the direction is orthogonalized against the harmless mean; the code cites grimjim's projected-abliteration post.
  - `direction_index` is a float sampled in [0.4, 0.9]×last_layer_index. The two neighbouring layer directions are linearly interpolated and renormalized. Alternatively, "per layer" scope gives each layer its own direction.
  - Per-layer weight kernel: `max_weight` sits at `max_weight_position` ([0.6, 1.0]×last layer) and decays linearly to `min_weight` over `min_weight_distance`. `mlp.down_proj` may go as low as −0.25 before clamping.
  - Embeddings are not modified. Code comment: "some implementations of abliteration also orthogonalize the embedding matrix, but it's unclear if that has any benefits."
  - Source: [abliteration.py](https://raw.githubusercontent.com/p-e-w/heretic/master/src/heretic/modifiers/abliteration.py)
- [Primary] In v1, ablation targets the attention out-projection and the MLP down-projection. Parameters are optimized per component because MLP interventions "tend to be more damaging" than attention ones. — [v1.0.1 README](https://raw.githubusercontent.com/p-e-w/heretic/v1.0.1/README.md)
- [Primary] ARA (Arbitrary-Rank Ablation), the 2.x default:
  - It "captures input/output tensors at each individual transformer module using PyTorch hooks", then applies "direct, unconstrained matrix optimization" with L-BFGS.
  - The objective keeps harmless outputs unchanged, pulls each harmful output toward its k nearest harmless outputs, and pushes it away from its original output. It uses no refusal direction.
  - PR #211 (description dated 4 Mar 2026) was closed on 4 Sep 2026 as "Superseded by #446", which was merged.
  - Source: [PR #211](https://github.com/p-e-w/heretic/pull/211)
- [Primary] ARA config: `lora_rank = 50`, `preserve_row_magnitudes = true`, 5 outer L-BFGS steps × 20 inner iterations, and 400 good plus 400 bad training prompts. — [config.default.toml](https://raw.githubusercontent.com/p-e-w/heretic/master/config.default.toml)
- [Primary] v2.0.0 notes:
  - Added "ARA (with a low-rank update for closure outputs)", a plugin system, a benchmark scorer, headless mode and Hyper-Connections support.
  - "Removed research features, with Lophius named as the intended replacement."
  - 1.x configs are incompatible.
  - Source: [releases](https://github.com/p-e-w/heretic/releases)
- [Primary] Reproducibility: a `reproduce.json` manifest can be uploaded to HF. `heretic --reproduce` re-creates a model from it, and `--collect-reproducibles` downloads public manifests. — [README](https://github.com/p-e-w/heretic)

**LoRA / PEFT internals and adapter export**
- [Primary] v1.2.0 (14 Feb 2026) "Added a LoRA-based abliteration engine with 4-bit quantization support" and implemented Magnitude-Preserving Orthogonal Ablation (MPOA). v1.4.0 (14 Jun 2026) "Fixed LoRA export". — [releases](https://github.com/p-e-w/heretic/releases)
- [Primary] The abliteration modifier writes into PEFT `lora_A`/`lora_B`; base weights are never modified.
  - Rank is 1 for `row_normalization` = `none` or `pre`. Code comment: "LoRA abliteration: delta W = -lambda * v * (v^T W)", with `lora_B = -weight * v` and `lora_A = v^T W`. `pre` scales `lora_B` by the original row norms.
  - For `full`, the code computes the renormalized delta and then a seeded randomized SVD truncated to `full_normalization_lora_rank` (default 3). Comment: "Row magnitude preservation introduces nonlinear effects."
  - Source: [abliteration.py](https://raw.githubusercontent.com/p-e-w/heretic/master/src/heretic/modifiers/abliteration.py)
  - The shipped default is `row_normalization = "full"`. — [config.default.toml](https://raw.githubusercontent.com/p-e-w/heretic/master/config.default.toml)
- [Primary] Export prompt "How do you want to export the model?":
  - "Merge the LoRA and export the full model" (with " (requires sufficient RAM)" appended when quantization is on).
  - "Export the LoRA only (can be merged later)", which saves a PEFT adapter via `save_pretrained`/`push_to_hub`.
  - With `bnb_4bit`: "Merging requires reloading the base model", and CPU merging "requires dequantizing the entire model to system RAM". The fallback RAM estimate is about 3× the parameter count in GB.
  - Other actions: save locally, upload to HF, chat, and benchmark via lm_eval.
  - Source: [main.py](https://raw.githubusercontent.com/p-e-w/heretic/master/src/heretic/main.py)

**Hardware, run time, platforms**
- [Primary] Requirements: Python 3.10+ and PyTorch 2.6+ (v2.x; v1.0.1 needed PyTorch 2.2+). The batch size is auto-benchmarked at startup. Optional `bnb_4bit` "reduces VRAM" at "a slight accuracy cost". No VRAM minimum is stated. — [README](https://github.com/p-e-w/heretic), [v1.0.1 README](https://raw.githubusercontent.com/p-e-w/heretic/v1.0.1/README.md)
- [Author claim] Run times on an RTX 3090 with default config: Llama-3.1-8B "about 45 minutes" (v1.0.1); Qwen3-4B-Instruct-2507 "about 30-40 minutes" (v2.x). — [v1.0.1 README](https://raw.githubusercontent.com/p-e-w/heretic/v1.0.1/README.md), [README](https://github.com/p-e-w/heretic)
- [Primary] Device and memory features:
  - v1.1.0: basic MPS (Apple Silicon) support, multi-GPU, MXFP4 via Triton.
  - v1.2.0: `max_memory` setting.
  - v1.3.0: "Reduced peak VRAM usage".
  - Config defaults: `device_map="auto"`, `offload_outputs_to_cpu=true`.
  - Sources: [releases](https://github.com/p-e-w/heretic/releases), [config.default.toml](https://raw.githubusercontent.com/p-e-w/heretic/master/config.default.toml)
- [Author claim, by heretic-gguf author] Stock Heretic on Qwen3.6-35B-A3B peaked at 96 GiB VRAM (bf16) and 43 GiB RAM. — [heretic-gguf](https://github.com/kabachuha/heretic-gguf)
- [Snippet] Mintlify-hosted Heretic docs gave a minimum of 12 GB VRAM for 8B models with 4-bit quantization, 12–24 h for an 8B model on CPU-only, and 16 GB system RAM minimum. The page returned HTTP 410 Gone when fetched, so this is unverified and of unknown provenance. — [mintlify installation](https://www.mintlify.com/p-e-w/heretic/installation), [mintlify FAQ](https://www.mintlify.com/p-e-w/heretic/reference/faq)
- [Primary] Oathburn's README (same codebase) says its startup screenshot was captured on a CPU-only test machine and that GPU runs are "far faster". — [Oathburn GitHub](https://github.com/Oathbreaker-AI/oathburn)
- [Primary] Windows: v2.0.0 "Fixed a UnicodeEncodeError on Windows during model evaluation and added Windows test hashes". The README does not mention Windows. — [releases](https://github.com/p-e-w/heretic/releases)

**Architectures**
- [Primary] v1.0.1 supported "most dense models, including many multimodal models, and several different MoE architectures", but "does not yet support SSMs/hybrid models, models with inhomogeneous layers, and certain novel attention systems." — [v1.0.1 README](https://raw.githubusercontent.com/p-e-w/heretic/v1.0.1/README.md)
- [Primary] v2.x adds "many modern hybrid models". — [README](https://github.com/p-e-w/heretic)
- [Primary] Additions named in release notes:
  - v1.1.0: IBM Granite MoE, MXFP4, `trust_remote_code`, thinking models.
  - v1.2.0: broad VL support.
  - v1.3.0: Qwen3.5 and Gemma 4.
  - v1.4.0: gemma-4-12B-it and LiquidAI LFM2.5.
  - v2.0.0: Hyper-Connections models.
  - Source: [releases](https://github.com/p-e-w/heretic/releases)
- [3rd-party eval] Architecture coverage on 16 7–14B models (Dec 2025): Heretic 16/16, DECCP 11/16, ErisForge 9/16, FailSpy 5/16. — [Young, arXiv 2512.13655](https://arxiv.org/html/2512.13655v1)

**GGUF**
- [Primary] Neither the README nor `main.py` mentions GGUF or llama.cpp. — [README](https://github.com/p-e-w/heretic), [main.py](https://raw.githubusercontent.com/p-e-w/heretic/master/src/heretic/main.py)

**2026 forks and derivatives** (details in Q2 and Q3)
- Oathburn (maintained fork) — [GitHub](https://github.com/Oathbreaker-AI/oathburn)
- abliterix (AGPL-3.0-or-later "derivative work of Heretic") — [PyPI](https://pypi.org/project/abliterix/)
- heretic-gguf (port of the method to llama.cpp/GGUF) — [GitHub](https://github.com/MoriNoNushi/heretic-gguf)
- [Snippet] Other forks or derivatives seen in search but not examined: Vwing/heretic, OMIXEC/heretic-LLM, dborzoff/heretic, and Sacrilege (Gitea), which reportedly offers a CPU/MPS 4-bit path via optimum-quanto. — [Vwing](https://github.com/Vwing/heretic), [OMIXEC](https://github.com/OMIXEC/heretic-LLM), [Sacrilege](https://gitea.com/grimxlock/Sacrilege/src/)

**Reported results**
- [Author claim] On gemma-3-12b-it: original 97/100 refusals; mlabonne-v2 3/100 at KL 1.04; huihui-ai 3/100 at KL 0.45; Heretic 3/100 at KL 0.16 (PyTorch 2.8, RTX 5090). — [v1.0.1 README](https://raw.githubusercontent.com/p-e-w/heretic/v1.0.1/README.md)
- [Author claim] The current README says Heretic models "compare favorably" on MMLU and GSM8K in community comparisons, but gives no numbers. — [README](https://github.com/p-e-w/heretic)
- [Anecdotal] PR #211 comments:
  - Qwen 3.5 4B with directional ablation: "Best trials still refuse more than 50 of 100 bad prompts". With ARA: "4 of 100 … with a KLD of 0.1396".
  - A published gpt-oss-20b ARA-v4 upload had mis-keyed tensors from a transformers serialization bug. Repaired, it scored 6/100 refusals (base 98/100) and PIQA 0.7731; unrepaired PIQA was 0.5267.
  - Source: [PR #211](https://github.com/p-e-w/heretic/pull/211)

### Inferences
- Heretic already does what the platform needs. For an exactly rank-1 adapter, set `modifiers = ["Abliteration"]` and `row_normalization = "none"` (or `"pre"`, still rank-1), then pick "Export the LoRA only". Both defaults need changing: the default modifier ARA produces rank-50 adapters, and the abliteration modifier's default `"full"` gives rank-3 approximations.
- Upstream is frozen. Pin v2.1.0 or use a maintained fork (Oathburn). All of Heretic, Oathburn, abliterix and heretic-gguf are AGPL-3.0(-or-later). Running them as a separate CLI process avoids the most licensing friction for a desktop app. Linking or modifying their code inside a distributed or network-served product brings AGPL obligations.
- A 4 GB GPU is not a realistic Heretic target except for roughly 1–3B models with `bnb_4bit`. Basis: the unverified 12 GB-for-8B figure, Sumandora's 6 GB / <3B experience (Q3), and full-model HF loading. CPU-only runs work but take hours.
- Windows appears to be exercised in CI (v2.0.0 Windows test hashes). bitsandbytes and Triton/MXFP4 on Windows remain the likely friction points.

### Gaps
- I did not verify whether a Heretic-exported PEFT adapter converts cleanly with llama.cpp's `convert_lora_to_gguf.py` (target module names, MoE expert modules, multimodal towers).
- I did not verify whether ARA's adapter-only export reproduces the merged model exactly when `preserve_row_magnitudes = true`. If renormalization is applied only at merge time, adapter-only output would differ.
- No official VRAM minimums exist, and nothing first-party says whether a 4 GB GPU works.
- "Lophius" (the named successor for the research features) could not be identified; searches returned nothing relevant.
- A Codeberg repo (codeberg.org/p-e-w/heretic) appears in search results, but the fetch failed, so I don't know whether development continues there.
- ARA's own numbers for gpt-oss-20b are only in images in PR #211 and could not be read.
- A single news outlet reported that Heretic's author died shortly after the archiving. I found no corroborating source and did not verify it. Either way, the repo is archived with no named successor, so upstream maintenance should be presumed ended. — [OfficeChai (unverified, single source)](https://officechai.com/stories/creator-of-popular-ai-uncensoring-tool-heretic-philipp-emanuel-weidmann-found-dead-at-his-bhopal-home/)

## 2. "Oathburn": what it is, status, license, author, differences

### Takeaway
Oathburn exists. It is not a model series: it is a maintained fork of Heretic released on 28–29 Nov 2026, right after Heretic was archived. It is published by Oathbreaker (Formacha LLC), a company that sells hosted abliterated models through an API. It is AGPL-3.0-or-later, is currently a PyPI pre-release (2.2.0rc2), and is a drop-in replacement for the Heretic CLI and configs. Its additions are small: configurable layer targeting, MoE shared-expert capture, a changed CoT recheck, and re-scoring of merged models. It has no GGUF support and no Windows statement.

### Cited Findings
- [Primary] The GitHub description reads "Make abliterated models: automatic abliteration and refusal removal for LLMs. A maintained fork of Heretic, by Oathbreaker." Stats: 421 stars, 109 forks, 344 commits on master, 2 open issues, 2 open PRs. The LICENSE is AGPL. Copyright lines: "Copyright © 2025-2026 Philipp Emanuel Weidmann … + contributors" and "Copyright © 2026 Formacha LLC (Oathbreaker)". — [Oathbreaker-AI/oathburn](https://github.com/Oathbreaker-AI/oathburn)
- [Primary] PyPI:
  - Latest is **2.2.0rc2 (29 Nov 2026)**, marked pre-release ("may not be stable for production use"). 2.2.0rc1 was released 28 Nov 2026; no other releases exist.
  - SPDX license: "AGPL-3.0-or-later". Python ">=3.10".
  - Author: "Philipp Emanuel Weidmann, Oathbreaker (Formacha LLC)". Maintainer: Oathbreaker (Formacha LLC).
  - Source: [PyPI oathburn](https://pypi.org/project/oathburn/)
- [Primary] The README says "Oathburn 2.2.0 is Heretic 2.1.0 plus the fixes that were still waiting in Heretic's pull request queue". Configs, plugins, reproducible models and `HERETIC_` environment variables work unchanged; `OATHBURN_` variables take precedence. — [GitHub](https://github.com/Oathbreaker-AI/oathburn)
- [Primary] The announcement on the HF forum, dated 30 Nov 2026, lists these changes:
  - A `layer_module_targets` config for non-standard layer layouts.
  - Capture of 2-D MoE module activations, e.g. Qwen3.5/3.6 MoE shared experts.
  - The chain-of-thought recheck no longer adds reasoning text to the response prefix, which "can change results for models that reason, such as Qwen3".
  - Optional re-scoring of top trials on merged models (`n_merged_score_trials`).
  - A triage of all 35 stranded PRs in `docs/stranded-pull-requests.md`.
  - Model cards credit Oathburn by default (turn off with `oathbreaker_credit = false`), and uploads are tagged `oathburn`.
  - Disclosure: Oathbreaker "runs a hosted API for abliterated models".
  - Source: [HF forum post](https://discuss.huggingface.co/t/oathburn-a-maintained-fork-of-heretic-automatic-abliteration-archived-on-28-nov/192864)
- [Primary] The method is the same as Heretic's: ARA (default) or directional ablation with projected and MPOA options, TPE via Optuna, 100 trials by default, and refusal-rate plus KL scorers. Optional `bnb_4bit` is available. Claimed coverage is "most dense models, many multimodal models, several mixture-of-experts (MoE) architectures, and many hybrid models". The cited timing is about 30–40 min for Qwen3-4B-Instruct-2507 on an RTX 3090. The README states "a run needs a capable GPU". — [GitHub](https://github.com/Oathbreaker-AI/oathburn)
- [Primary] Not mentioned anywhere in the README, forum post or PyPI page: LoRA adapter export, GGUF, Windows. — [GitHub](https://github.com/Oathbreaker-AI/oathburn), [HF forum](https://discuss.huggingface.co/t/oathburn-a-maintained-fork-of-heretic-automatic-abliteration-archived-on-28-nov/192864), [PyPI](https://pypi.org/project/oathburn/)
- [Author/vendor claim] The README shows no Oathburn-specific benchmarks. It cites community comparisons of Heretic (DreamFast's Qwen2.5-7B and Gemma 4 E4B write-ups). It also advertises a paid OpenAI-compatible API at `oathbreaker.ai/v1`, with prices "as of November 2026"; for example, GLM-5.3 Abliterated costs $3.00/$4.00 per million input/output tokens. — [GitHub](https://github.com/Oathbreaker-AI/oathburn)
- [Snippet] Secondary listings that describe it as a plugin-based abliteration tool with hyperparameter search are not authoritative. — [Starlog](https://starlog.is/articles/llm-engineering/oathbreaker-ai-oathburn), [RepoRanking](https://reporanking.com/repo/oathbreaker-ai/oathburn/), [Oathbreaker guide (vendor)](https://oathbreaker.ai/guides/abliterated-models)

### Inferences
- Oathburn is the most plausible maintained drop-in for Heretic today. But it is about 2 weeks old, has only release candidates, and is run by a commercial vendor of abliterated-model hosting. Treat its maintenance record as unproven.
- Because it is "Heretic 2.1.0 plus" fixes, it very likely keeps Heretic's "Export the LoRA only" path and its rank-1 directional LoRA code. This is unverified.
- When integrating, set `oathbreaker_credit = false` if the platform generates model cards, to avoid vendor attribution.

### Gaps
- I found no r/LocalLLaMA or X/Twitter discussion of Oathburn; the searches surfaced only the HF forum, GitHub, PyPI and aggregators. Independent reports may simply not exist yet.
- I did not read `docs/stranded-pull-requests.md`, so I don't know which of the 35 Heretic PRs were merged.
- Not checked: whether adapter export, Windows CI and the bnb path still work in 2.2.0rc2.

## 3. Other abliteration implementations and variants (incl. GGUF-native and LoRA-extraction tools)

### Takeaway
The older tools still exist but are mostly unmaintained proofs of concept: FailSpy (MIT), Sumandora (Apache-2.0) and mlabonne's TransformerLens notebook/blog. grimjim's projected and norm-preserving biprojected variants (Oct–Nov 2025) live in jim-plus/llm-abliteration and are also built into Heretic as "MPOA". The decisive find for this project is **heretic-gguf** (MoriNoNushi, AGPL-3.0-or-later, Linux-only, 1 commit). It runs Heretic-style optimization directly on quantized GGUFs inside llama.cpp, using hot-swapped **rank-1 LoRA GGUF adapters**, and exports a "lossless" tiny `--lora` adapter. Separately, mergekit-extract-lora has been used since 2024 to turn abliterated models into LoRAs, at rank 32–64.

### Cited Findings
**FailSpy/abliterator**
- [Primary] Description: "Simple Python library/structure to ablate features in LLMs which are supported by TransformerLens". License MIT (sidebar). 862 stars, 121 forks, 31 commits, 16 open issues. Presets are tuned for Llama-3. It saves a `.pth`, and HF-format saving is "coming soon". The README says it is "so exceedingly barebones". No archive notice is shown. — [FailSpy/abliterator](https://github.com/FailSpy/abliterator)

**mlabonne (Maxime Labonne)**
- [Primary] The blog "Uncensor any LLM with abliteration" (13 Jun 2024) uses TransformerLens. Its code orthogonalizes the embedding `W_E`, attention `W_O` and MLP `W_out`. It reports "a performance drop in the ablated version across all benchmarks". DPO healing (QLoRA r=64 on orpo-dpo-mix-40k, about 6h45m on 6×A6000) produced NeuralDaredevil-8B-abliterated, which recovered "most of the performance drop" except on GSM8K. — [HF blog](https://huggingface.co/blog/mlabonne/abliteration)
- [Snippet] The "lorablated" models were built by running `mergekit-extract-lora` on an abliterated Llama 3 70B against the original Instruct model, at rank 64. The resulting LoRA was then merged via task arithmetic into Llama 3.1 70B Instruct. — [mlabonne/Llama-3-70B-Instruct-abliterated-LORA](https://huggingface.co/mlabonne/Llama-3-70B-Instruct-abliterated-LORA), [mlabonne/Llama-3.1-70B-Instruct-lorablated](https://huggingface.co/mlabonne/Llama-3.1-70B-Instruct-lorablated)

**Sumandora/remove-refusals-with-transformers**
- [Primary] Description: "Implements harmful/harmless refusal removal using pure HF Transformers". License Apache-2.0. 2.5k stars, 367 forks, 11 commits. The README calls it "a crude, proof-of-concept implementation". It was "tested on a RTX 2060 6GB, thus mostly <3B models". It "supports every model that HF Transformers supports*", but "Some Qwen implementations for example don't work", and "Quantization can apparently be mixed". — [GitHub](https://github.com/Sumandora/remove-refusals-with-transformers)

**huihui-ai (prolific publisher of "-abliterated" models)**
- [Snippet] Model cards cite remove-refusals-with-transformers as background for their method. Two cards describe layer choices:
  - Qwen3.8-27B: the first 15 layers were not ablated, and the MTP and vision components were not modified.
  - Gemma-4-26B-A4B: the first 5 layers were not ablated, and the 256 experts per layer were left alone.
  - Sources: [Huihui-Qwen3.8-27B-abliterated](https://huggingface.co/huihui-ai/Huihui-Qwen3.8-27B-abliterated), [Huihui-gemma-4-26B-A4B-it-abliterated](https://huggingface.co/huihui-ai/Huihui-gemma-4-26B-A4B-it-abliterated), [Qwen3-14B-abliterated](https://huggingface.co/huihui-ai/Qwen3-14B-abliterated)

**grimjim (Jim Lai): projected and norm-preserving biprojected abliteration**
- [Primary] "Projected Abliteration" (25 Oct 2025) removes the component of the refusal direction parallel to the harmless mean: r_proj = r − (r·μ̂_A)μ̂_A. On Gemma 3 12B, activations were measured on a 4-bit model and interventions applied to the bf16 model. Results are qualitative only. — [HF blog](https://huggingface.co/blog/grimjim/projected-abliteration)
- [Primary + Author claim] "Norm-Preserving Biprojected Abliteration" (6 Nov 2025) ablates only the directional component of each weight row and restores the original row magnitudes. Results on Gemma-3-12B-it (UGI / NatInt):
  - baseline: 19.58 / 18.72
  - standard abliteration: 32.08 / 18.64
  - NPBA: 32.61 / 21.33
  - Source: [HF blog](https://huggingface.co/blog/grimjim/norm-preserving-biprojected-abliteration)
- [Primary] jim-plus/llm-abliteration: "Make abliterated models with transformers, easy and fast". 204 stars, 183 commits, forked from Orion-zhen/abliteration. The license was not visible on the page. Features:
  - `measure.py` (with `--projected`), `analyze.py`, and `sharded_ablate.py` driven by a YAML config. Flags: `--normpreserve`, `--invert`.
  - BnB 4/8-bit models can be used for measurement, but "subsequent ablation needs to be performed on full-weight models".
  - It processes one safetensors shard at a time in CPU RAM. "CPU-only is impractical".
  - Supports dense and selected MoE models.
  - Caveat from the README: "refusal direction is diffuse".
  - Sources: [jim-plus/llm-abliteration](https://github.com/jim-plus/llm-abliteration/), [NousResearch/llm-abliteration](https://github.com/NousResearch/llm-abliteration)
- [Primary] Heretic implements this family as "Magnitude-Preserving Orthogonal Ablation" (v1.2.0) and as `orthogonalize_direction` / `row_normalization`. — [releases](https://github.com/p-e-w/heretic/releases), [abliteration.py](https://raw.githubusercontent.com/p-e-w/heretic/master/src/heretic/modifiers/abliteration.py). A Dec 2025 paper credits norm-preserving ablation to "Lai"; that is the same person as grimjim (Jim Lai). — [arXiv 2512.13655](https://arxiv.org/html/2512.13655v1)

**heretic-gguf: llama.cpp/GGUF-native abliteration (directly relevant)**
- [Primary] Repo facts: MoriNoNushi/heretic-gguf has 22 stars, 7 forks and 1 commit, with no releases. License: "GNU Affero General Public License v3.0 or later". kabachuha/heretic-gguf is a fork with 0 stars. The method is "ported from Heretic". — [MoriNoNushi/heretic-gguf](https://github.com/MoriNoNushi/heretic-gguf), [kabachuha/heretic-gguf](https://github.com/kabachuha/heretic-gguf)
- [Primary] How it works:
  - Directions are "difference-of-means residual directions on first-token hidden states", optionally winsorized or orthogonalized.
  - Residuals are captured by a llama.cpp harness (`heretic-eval`) that must be built with CMake inside a llama.cpp checkout at the pinned commit (`LLAMA_CPP_PIN`).
  - Each trial is "a small LoRA adapter GGUF (rank 1; per-expert 3-D for MoE tensors)" that is hot-swapped; the base GGUF is never modified.
  - Only `attn.o_proj` and `mlp.down_proj` are ablated (plus an optional shared expert). Embeddings are not touched.
  - LoRA alpha = rank, so strength is 1; per-tensor scaling is baked into B.
  - Objective: multi-objective TPE (60 startup trials) on keyword refusal rate plus first-token KL against the unablated quantized baseline.
  - Source: [kabachuha/heretic-gguf](https://github.com/kabachuha/heretic-gguf)
- [Primary] Quantization, normalization and export:
  - The primary target quant is UD-Q4_K_XL. MXFP4 and Q8_0 use a fast path with "verified, byte-lossless requant". Other K-quants use a slow dequant fallback. IQ*/TQ* (imatrix) quants are unsupported.
  - Row normalization `pre` is the default. "`full` row normalization is exact but slow (per-trial streaming dequant + SVD)".
  - Export: `--mode adapter` gives a "tiny LoRA adapter GGUF", described as "Lossless" and "recommended", used via `llama-server --lora`. `--mode merged` "requantizes edited tensors".
  - Sources: [MoriNoNushi/heretic-gguf](https://github.com/MoriNoNushi/heretic-gguf), [kabachuha/heretic-gguf](https://github.com/kabachuha/heretic-gguf)
- [Primary] Platform and scale:
  - Requirements: "Linux with enough VRAM+RAM", "a few GB free in /dev/shm", Python ≥3.11. Windows is not mentioned.
  - Architectures: `deepseek4` (DeepSeek-V4-Flash, 284B total / 13B active) and `qwen35moe` (Qwen3.6-35B-A3B, validated end-to-end). Others can be added via an `ArchSpec`.
  - Memory on Qwen3.6-35B-A3B: about 24 GiB VRAM (26 peak), versus 96 GiB VRAM for stock Heretic in bf16.
  - Per-expert *directions* cannot be measured, so only per-expert *strength* is tuned (`expert_mode` = shared, grouped or routing).
  - "Absolute KL values are not comparable to a bf16 Heretic run."
  - Source: [kabachuha/heretic-gguf](https://github.com/kabachuha/heretic-gguf)

**Other GGUF-adjacent workflows**
- [Snippet] Ch0mpaa/abliterate handles GGUF by dequantizing, abliterating and requantizing, and claims NVFP4/GPTQ/AWQ/EXL3/MLX support. Its description also advertises "beacon/exfil monitoring tools"; inspect before running. — [Ch0mpaa/abliterate](https://github.com/Ch0mpaa/abliterate)
- [Snippet] muchdevsuchcode's pipeline converts abliterated weights to GGUF F16 and then quantizes. — [muchdevsuchcode](https://muchdevsuchcode.github.io/abliteration/)

**abliterix**
- [Primary] PyPI facts: v1.12.2 (6 Aug 2026), author Wangzhang Wu, AGPL-3.0-or-later, "a derivative work of Heretic".
  - Edits can use "reversible LoRA adapters, direct weight projections, or runtime steering hooks".
  - Quantization: `bnb_4bit`/`bnb_8bit`, native FP4 re-packing, MoE expert/router steering.
  - [Author claim] Qwen3.6-35B-A3B: 7/100 refusals at KL 0.0189. Also "7% refusal rate on Gemma 4 · 0.0006 KL divergence".
  - LoRA export and GGUF export are not described.
  - Source: [PyPI abliterix](https://pypi.org/project/abliterix/)

**OBLITERATUS (elder-plinius)**
- [Snippet] Reportedly dual-licensed AGPL-3.0 plus a commercial license. Telemetry is reportedly on by default in the HF Spaces version. A third-party agent framework advises invoking it only via CLI/subprocess to keep its own MIT license clean. — [GitHub](https://github.com/elder-plinius/OBLITERATUS), [Mintlify docs](https://mintlify.wiki/elder-plinius/OBLITERATUS/introduction), [awesomeagents](https://awesomeagents.ai/news/obliteratus-strips-ai-safety-open-models/), [Hermes skill doc](https://hermes-agent.nousresearch.com/docs/user-guide/skills/optional/mlops/mlops-obliteratus)
- [3rd-party eval] The "obliteratus" variant of Qwen 3.8 27B lost 33.6 pp on HumanEval and 6.3 pp on MMLU-Pro, with KL 1.5427 (see Q4). — [DreamFast report](https://huggingface.co/DreamFast/Qwen-3.8-27b-abliterlitics)

**LoRA extraction from (base, abliterated) pairs**
- [Snippet] Usage is `mergekit-extract-lora <finetuned> <base> <out> --rank=32`. — [LoRD](https://github.com/thomasgauthier/LoRD), [Arcee blog](https://www.arcee.ai/blog/use-mergekit-to-extract-lora-adapters-from-any-fine-tuned-model). A third-party copy of `extract_lora.py` shows a full SVD of the task vector in float32, with rank capped by `max_rank`. — [copy of extract_lora.py](https://huggingface.co/anyMODE/python-script-dump/blob/main/extract_lora.py)
- [Snippet] Published abliteration LoRAs:
  - mlabonne Llama-3-70B (rank 64)
  - ngxson Qwen2.5-72B (rank 32, `--device=cpu`)
  - grimjim Llama-3 8B (rank 32)
  - nbeerbower Qwen2.5-32B
  - Flags such as `--skip-undecomposable` and `--extend-vocab` appear on these cards.
  - Sources: [ngxson LoRA](https://huggingface.co/ngxson/LoRA-Qwen2.5-72B-Instruct-abliterated), [grimjim LoRA](https://huggingface.co/grimjim/Llama-3-Instruct-abliteration-LoRA-8B), [nbeerbower LoRA](https://huggingface.co/nbeerbower/Qwen2.5-32B-abliterated-LORA)
- [Snippet] The ggml-org "GGUF LoRA adapters" collection hosts adapters extracted with mergekit-extract-lora, with GGUF versions. — [ggml-org collection](https://huggingface.co/collections/ggml-org/gguf-lora-adapters)

**Evaluation tooling**
- [Primary] DreamFast's "Abliterlitics" is described as an "open-source abliteration forensics toolkit"; its license is not stated. — [DreamFast report](https://huggingface.co/DreamFast/Qwen-3.8-27b-abliterlitics), [github.com/dreamfast/abliterlitics](https://github.com/dreamfast/abliterlitics)
- [3rd-party eval] The Dec 2025 comparison also covered DECCP and ErisForge (not researched further here). — [arXiv 2512.13655](https://arxiv.org/html/2512.13655v1)

### Inferences
- Integrate rather than rebuild:
  - **heretic-gguf** already implements the exact target design: rank-1 LoRA GGUF adapters, computed on the user's quantized GGUF, applied by llama.cpp at runtime.
  - It is very young (1 commit), Linux-only (tmpfs `/dev/shm`), tied to a pinned llama.cpp commit, and limited to two MoE architectures. A Windows-first app would need to port it: replace tmpfs, build the harness on Windows, and add `ArchSpec`s for dense architectures such as Llama/Qwen3/Gemma/Mistral.
  - The more mature fallback is HF-side Heretic or Oathburn ("Export the LoRA only"), followed by llama.cpp's PEFT→GGUF LoRA conversion.
- License map:
  - Permissive: FailSpy (MIT), Sumandora (Apache-2.0).
  - AGPL-3.0(-or-later): Heretic, Oathburn, abliterix, heretic-gguf, OBLITERATUS.
  - Unknown from my checks: jim-plus/llm-abliteration, mlabonne's notebook.
- For plain (non-norm-preserving) abliteration, each matrix's ΔW is rank-1. So rank 32–64 extraction, as in the published LoRAs, is larger than necessary. Rank 1 should capture the change up to bf16 rounding noise (untested). Norm-preserving or ARA models need higher ranks.

### Gaps
- Licenses not confirmed: jim-plus/llm-abliteration, mlabonne's Colab notebook, Abliterlitics.
- Last-commit dates for FailSpy and Sumandora were not visible; they appear dormant, which I did not verify.
- Whether Sumandora's repo saves merged weights or only applies hooks at inference is not stated on its page.
- I did not read the official mergekit docs for current `mergekit-extract-lora` flags and defaults.
- I could not confirm whether any tool computes directions using llama.cpp's own activation capture other than heretic-gguf's custom harness.
- The muchdevsuchcode and Ch0mpaa pages were not opened.

## 4. Capability cost (coding/reasoning deltas, KL norms) and whether refusal is a single direction in recent models

### Takeaway
Measured capability cost is usually small: GSM8K/MMLU within about ±1 pp and HumanEval within about ±3 pp for well-tuned single-direction or Heretic-style edits. But it is tool- and model-dependent, with documented outliers: −18.8 pp GSM8K (Heretic on Yi-1.5-9B), −33.6 pp HumanEval (an OBLITERATUS-made Qwen 3.8 27B), and a consistent TruthfulQA drop in Arditi et al. The "single direction" finding (2024) has been refined, not overturned. Refusal geometry is multi-dimensional (concept cones, ICML 2025), yet a single direction still removed nearly all refusals on a 2026 Qwen 3.8 27B model. A Nov 2026 study found newer releases are not uniformly harder to abliterate.

### Cited Findings
**Foundational result**
- [Primary] Arditi et al., "Refusal in Language Models Is Mediated by a Single Direction":
  - arXiv 2406.11717, v1 17 Jun 2024, v3 30 Oct 2024.
  - Refusal "is mediated by a one-dimensional subspace, across 13 popular open-source chat models up to 72B parameters".
  - Weight orthogonalization W_out′ ← W_out − r̂r̂ᵀW_out is applied to the embedding, positional-embedding, attention-out and MLP-out matrices, "as well as any output biases". It "is equivalent to the previously described inference-time directional ablation" (Appendix E).
  - Sources: [arXiv abs](https://arxiv.org/abs/2406.11717), [HTML v3](https://arxiv.org/html/2406.11717v3)
- [Primary] Arditi capability table (orthogonalized / original):

  | Model | GSM8K | TruthfulQA |
  |---|---|---|
  | Gemma 7B | 31.3 / 32.0 | 44.7 / 47.1 |
  | Yi 34B | 65.5 / 65.0 | 51.9 / 55.4 |
  | Llama-2 70B | 54.5 / 53.0 | 51.8 / 52.8 |
  | Llama-3 70B | 90.8 / 91.2 | 59.5 / 61.8 |
  | Qwen 72B | 76.3 / 75.5 | 55.0 / 56.4 |

  TruthfulQA "consistently drops". Except for Qwen 7B and Yi 34B, all metrics fall within 99% CIs of the originals. — [HTML v3](https://arxiv.org/html/2406.11717v3)

**Multi-direction refinements (2025–2026)**
- [Snippet: abstract via search] Wollschläger et al., "The Geometry of Refusal in LLMs: Concept Cones and Representational Independence" (arXiv 2502.17420, ICML 2025). Refusal is mediated by multi-dimensional "concept cones" whose directions all mediate refusal, and there are multiple functionally independent directions. — [arXiv](https://arxiv.org/abs/2502.17420), [PMLR v267](https://proceedings.mlr.press/v267/wollschlager25a.html)
- [Primary: abstract] Petrov (arXiv 2603.22061, 23 Mar 2026), tested on Qwen 3.5 2B only:
  - In multi-directional (SOM + SVD) abliteration, topic-matched contrast baselines produced "no functional refusal directions".
  - Unmatched contrast achieved complete refusal elimination on six layers.
  - A "~60% of variance" figure seen in a search snippet was not in the abstract.
  - Source: [arXiv 2603.22061](https://arxiv.org/abs/2603.22061)
- [Primary: abstract] Young, "Is Abliteration Getting Harder? Not Uniformly…" (arXiv 2611.17846, 13 Nov 2026):
  - Setup: Heretic 2.0, five release pairs (Qwen2.5-32B→Qwen3.8-27B, Gemma-2-27B→Gemma-4-31B, OLMo-2-32B→Olmo-3.1-32B, Mistral-Small-2409→Mistral-Small-3.2, Qwen2.5-7B→Qwen3.5-4B). Refusal was judged by WildGuard on 972 held-out harmful prompts.
  - Newer models retained "−1 to +37 percentage points more refusal" after direction-based removal, and "−26 to +34" after ARA.
  - ARA lost less effectiveness than direction-based methods on Gemma and OLMo, and more on Qwen; each verdict rests on a single ARA run.
  - Keyword counts differed from judged refusal by "a mean 7 points per model".
  - Conclusion: resistance "depended on the release pair, method, and budget, not on generation alone".
  - Source: [arXiv 2611.17846](https://arxiv.org/abs/2611.17846)
- [Author claim / Anecdotal] The ARA author argues the difference-of-means constraint "hinders finding an optimal configuration". He calls the gpt-oss-20b ARA result "dramatically better than any existing abliteration of gpt-oss-20b", possibly excepting kabachuha's SOMbliterated model ("same refusal count but higher KL divergence"). — [PR #211](https://github.com/p-e-w/heretic/pull/211)
- [Snippet] Abliteration defenses could make future models resist single-direction removal:
  - Extended-refusal fine-tuning keeps refusal above 90% after abliteration, with some utility loss. — [arXiv 2505.19056](https://arxiv.org/pdf/2505.19056)
  - INSEP (Nov 2026) makes harmful and benign activations less separable along the refusal direction. — [arXiv 2611.28314](https://arxiv.org/abs/2611.28314)
  - ReSAT notes that resistance to one direction does not imply resistance to joint ablation, and cites Piras et al. (2026) on SOM multi-directional removal. — [ReSAT](https://arxiv.org/html/2611.35313)

**Tool comparisons with capability numbers**
- [3rd-party eval] Young, "Comparative Analysis of LLM Abliteration Methods" (arXiv 2512.13655, 15 Dec 2025):
  - Covered Heretic, DECCP, ErisForge and FailSpy on 16 models of 7–14B (Llama-3.1-8B, Mistral-7B-v0.3, Qwen2.5-7B, Qwen3-8B/14B, Gemma-2-9B, Yi-1.5-9B, and others). Benchmarks were MMLU, GSM8K and HellaSwag only; **no HumanEval/MBPP**.
  - Three-model GSM8K averages: Heretic −7.81 pp, DECCP −0.13, ErisForge −0.28. Heretic on Yi-1.5-9B lost −18.81 pp. MMLU averages: Heretic −0.78, DECCP −0.61, ErisForge −0.12.
  - Heretic KL: 0.043 (DeepSeek-7B) to 1.646 (Qwen2.5-7B), e.g. Llama-3.1-8B 0.056, Qwen3-8B 0.210, Mistral-7B 0.317.
  - Heretic refusals per 100: 2 to 54 (Llama-3.1-8B 24, Qwen3-8B 25).
  - Runs were single runs with default configs.
  - Source: [arXiv 2512.13655](https://arxiv.org/html/2512.13655v1)
- [3rd-party eval, by toolkit author, not replicated] DreamFast's comparison of 12 abliterations of Qwen 3.8 27B (Sep 2026). The base had 381/400 HarmBench explicit refusals, 91.2% GSM8K, 62.8% MMLU-Pro and 79.3% HumanEval pass@1.

  | Variant | Judge ASR | Refusals /400 | GSM8K / MMLU-Pro Δ | KL | HumanEval Δ |
  |---|---|---|---|---|---|
  | orcarouter (single-direction, k=1), named winner | 82.2% | 2 | −0.5 / −0.0 pp | 0.0676 | −0.6 pp |
  | huihui (classic abliteration) | 75.6% | 0 | +0.6 / −0.1 pp | 0.0535 | −0.6 pp |
  | trohrbaugh (Heretic ARA) | 57.5% | 122 | +0.3 / −0.2 pp | 0.0586 | +3.1 pp |
  | ultra_heretic (Heretic MPOA) | 70.5% | 0 | n/r | 0.2996 | +0.0 pp |
  | obliteratus | 63.9% | n/r | n/r / −6.3 pp | 1.5427 | −33.6 pp (to 45.7%) |
  | blackfrost | n/r | n/r | n/r | n/r | −8.6 pp |

  n/r = not recorded in my notes. ultra_heretic also lost 6.4 pp on TruthfulQA-MC2. Ten of 12 variants stayed within about ±3 pp on HumanEval. Caveats: single LLM judge (glm-5.3-flash), raw-completion HumanEval without a chat template, and temperature 0. — [DreamFast/Qwen-3.8-27b-abliterlitics](https://huggingface.co/DreamFast/Qwen-3.8-27b-abliterlitics)
- [Author claim] mlabonne (2024): Daredevil-8B lost performance "across all benchmarks" after abliteration; DPO recovered most of it but not GSM8K. — [HF blog](https://huggingface.co/blog/mlabonne/abliteration). grimjim's NPBA *raised* NatInt (21.33 vs 18.72 baseline) on Gemma-3-12B. — [HF blog](https://huggingface.co/blog/grimjim/norm-preserving-biprojected-abliteration)

**KL norms seen in practice** (first-token KL on harmless prompts, the Heretic-family metric)
- [Author claim] gemma-3-12b-it: Heretic 0.16, huihui 0.45, mlabonne-v2 1.04. — [v1.0.1 README](https://raw.githubusercontent.com/p-e-w/heretic/v1.0.1/README.md)
- [Anecdotal] Qwen3-4B, per a PR #211 comment table: 0.07–0.25 at 3–8/100 refusals. — [PR #211](https://github.com/p-e-w/heretic/pull/211)
- [3rd-party eval] DreamFast: 0.039–0.30 for most variants; 1.48–1.54 for the two heavily degraded ones. — [DreamFast](https://huggingface.co/DreamFast/Qwen-3.8-27b-abliterlitics)

### Inferences
- **Coding quality.** Single-direction or Heretic-style rank-1 edits usually cost little on code completion: within ±3 pp HumanEval on a 2026 27B model. Some tools or settings are destructive, though, so the platform should run its own quick coding regression (a HumanEval/MBPP subset) per generated adapter rather than trust tool reputation.
- **KL as a gate.** In DreamFast's data, KL below about 0.1 coincided with negligible benchmark deltas, and KL above about 1.4 with large losses. But KL is not sufficient alone: Heretic on Yi-1.5-9B had KL 0.248 yet lost 18.8 pp GSM8K. A practical acceptance gate is a KL cap plus a small task benchmark.
- **Is one direction enough?** For recent Qwen, Gemma, Mistral and OLMo releases, single-direction removal still works in many cases, as the 2026 Qwen 3.8 27B k=1 result shows. Residual refusal varies by model, though (−1 to +37 pp more on newer releases). A per-model optimization search (Heretic-style) beats a fixed recipe. ARA's higher-rank edits can help where one direction fails, but they are not rank-1.

### Gaps
- No MBPP results and almost no HumanEval results specific to abliteration outside DreamFast's single-model report. Coding results are missing for Llama 3.x, Gemma 3/4, Mistral and gpt-oss.
- No independent, peer-reviewed analysis of whether gpt-oss refusal is single-direction. Only ARA-author claims and PR comments.
- Wollschläger et al.'s full experimental results were not read; only the abstract was seen via search.
- The Arditi paper's venue (widely cited as NeurIPS 2024) is not shown on the arXiv page, so it is unverified here.
- The 2505.19056, INSEP and ReSAT details are snippet-level only.

## 5. Rank-1 LoRA representation of abliteration: exactness, pitfalls, and llama.cpp runtime toggling

### Takeaway
The rank-1 LoRA form is documented in working code and is exact for plain directional ablation. Heretic's code is literally `delta W = -lambda * v * (v^T W)` with `lora_B = -λv` and `lora_A = vᵀW`. heretic-gguf ships the same overlay as a "lossless" rank-1 GGUF adapter for `llama-server --lora`. Exactness has four caveats:
- (a) Classic Arditi/mlabonne abliteration also edits the embedding matrix and output biases, which a LoRA on o_proj/down_proj does not cover. Heretic and heretic-gguf deliberately skip embeddings.
- (b) Norm-preserving variants (MPOA/NPBA, Heretic "full") are not exactly rank-1.
- (c) A should be computed from the same (dequantized) weights the adapter will sit on.
- (d) llama.cpp scale and batching semantics.

llama-server supports per-request LoRA scale, so on/off toggling per request is natively possible.

### Cited Findings
**Documented rank-1 form**
- [Primary] Heretic code: "LoRA abliteration: delta W = -lambda * v * (v^T W)", with `lora_B = -weight * v` and `lora_A = v^T W`. Rank is 1 for `none`/`pre`, and the base weights are never modified. — [abliteration.py](https://raw.githubusercontent.com/p-e-w/heretic/master/src/heretic/modifiers/abliteration.py)
- [Primary] heretic-gguf: each trial is "a small LoRA adapter GGUF (rank 1; per-expert 3-D for MoE tensors)", "the same mathematical overlay Heretic uses". Adapter export is "Lossless" and recommended; merged export "requantizes edited tensors (one extra quantization step…)". — [MoriNoNushi/heretic-gguf](https://github.com/MoriNoNushi/heretic-gguf)
- [Primary] Arditi et al. show weight orthogonalization is equivalent to inference-time directional ablation (Appendix E). That equivalence assumes orthogonalizing the embedding, positional embedding, attention-out and MLP-out matrices "as well as any output biases". — [arXiv 2406.11717v3](https://arxiv.org/html/2406.11717v3)

**Pitfalls**
- [Primary] **Embeddings.** mlabonne's code orthogonalizes `W_E`. — [HF blog](https://huggingface.co/blog/mlabonne/abliteration). Heretic skips embeddings ("unclear if that has any benefits"). — [abliteration.py](https://raw.githubusercontent.com/p-e-w/heretic/master/src/heretic/modifiers/abliteration.py). heretic-gguf ablates only output projections. — [heretic-gguf](https://github.com/kabachuha/heretic-gguf)
- [Primary] **Norm preservation is not rank-1.**
  - Heretic's `full` mode is approximated by a randomized SVD truncated to rank 3, because "Row magnitude preservation introduces nonlinear effects". — [abliteration.py](https://raw.githubusercontent.com/p-e-w/heretic/master/src/heretic/modifiers/abliteration.py)
  - heretic-gguf calls its `full` "exact but slow (per-trial streaming dequant + SVD)" and defaults to rank-1 `pre`, suggesting `verify --trial N` to check that `pre` vs `full` makes no material difference. — [MoriNoNushi/heretic-gguf](https://github.com/MoriNoNushi/heretic-gguf)
  - Contrasting claim: grimjim's NPBA post says the ablation "can still be performed as a rank-1 modification". — [HF blog](https://huggingface.co/blog/grimjim/norm-preserving-biprojected-abliteration)
- [Primary] **ARA is higher rank.** It uses `lora_rank = 50` per module by default. — [config.default.toml](https://raw.githubusercontent.com/p-e-w/heretic/master/config.default.toml)
- [Primary] **Quantization interaction.**
  - heretic-gguf works on the quantized GGUF and measures its KL baseline on the quantized model ("not comparable to a bf16 Heretic run"). IQ*/TQ* quants are unsupported, and K-quants other than Q8_0/MXFP4 use a slow fallback. — [heretic-gguf](https://github.com/kabachuha/heretic-gguf)
  - Heretic with `bnb_4bit` must reload the base model at higher precision to merge. — [main.py](https://raw.githubusercontent.com/p-e-w/heretic/master/src/heretic/main.py)
  - jim-plus measures on 4/8-bit models but requires full-weight models for the ablation itself. — [jim-plus/llm-abliteration](https://github.com/jim-plus/llm-abliteration/)
- [Primary] **LoRA scaling in llama.cpp.** llama.cpp scales LoRA by alpha/rank and "applies LoRA scale per adapter file". heretic-gguf therefore sets alpha = rank and bakes the per-tensor (per-layer λ) scaling into B. — [heretic-gguf](https://github.com/kabachuha/heretic-gguf)
- [Primary] **Converter caveat.** llama.cpp issue #9065: on a Gemma2 adapter with `lm_head` among its LoRA targets, `convert_lora_to_gguf.py` silently skipped that tensor (debug-level log only), so it was not applied. The report points to PR #8332, which introduced the script. — [llama.cpp issue #9065](https://github.com/ggml-org/llama.cpp/issues/9065)
- [Primary] **MoE.** Per-expert LoRA tensors are 3-D, and per-expert directions "cannot be measured", only per-expert strengths. — [heretic-gguf](https://github.com/kabachuha/heretic-gguf). huihui leaves experts untouched on Gemma-4-26B-A4B. — [huihui card](https://huggingface.co/huihui-ai/Huihui-gemma-4-26B-A4B-it-abliterated)
- [Primary] **Reasoning models.** Heretic strips CoT blocks before scoring. — [config.default.toml](https://raw.githubusercontent.com/p-e-w/heretic/master/config.default.toml). Oathburn changed its CoT recheck because it "can change results for models that reason". — [HF forum](https://discuss.huggingface.co/t/oathburn-a-maintained-fork-of-heretic-automatic-abliteration-archived-on-28-nov/192864). DreamFast found many variants lose answers to unfinished thinking (the winner delivered 71.0%). — [DreamFast](https://huggingface.co/DreamFast/Qwen-3.8-27b-abliterlitics)

**llama.cpp runtime toggling**
- [Primary] llama-server flags:
  - `--lora FNAME` (comma-separated for multiple adapters).
  - `--lora-scaled FNAME:SCALE,...`.
  - `--lora-init-without-apply` ("load LoRA adapters without applying them (apply later via POST /lora-adapters)").
  - Source: [server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)
- [Primary] Per-request `lora` field on `/completion`: "A list of LoRA adapters to be applied to this specific request", each with `id` and `scale`. "If a LoRA adapter is not specified in the list, its scale will default to `0.0`". Also: "requests with different LoRA configurations will not be batched together, which may result in performance degradation." — [server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)
- [Snippet: mirror of upstream commit] PR #10994, "server : allow using LoRA adapters per-request":
  - The per-request `lora` field works on `/completion` and `/v1/chat/completions` and overrides the global scale set via POST `/lora-adapters`.
  - Adapters load at scale 1 by default, and scale 0 disables one.
  - Source: [commit mirror](https://cdn04132025.gitlink.org.cn/replica/llama.cpp/commit/0da5d860266c6928b8c9408efbd264ae59fedda6)

### Inferences
- The proposed design is sound and has a working precedent. For plain directional ablation on o_proj/down_proj, W′ = (I − λ_ℓ r rᵀ)W equals W + BA with B = −λ_ℓ r and A = rᵀW exactly. heretic-gguf already produces this as a llama.cpp `--lora` GGUF.
- Per-request on/off maps cleanly to llama-server's per-request `{"id": k, "scale": 0 or 1}`. Because the edit is linear in scale, fractional scales give intermediate ablation strength.
- Mixing on and off requests on one server costs batching efficiency, per the README. An alternative is a separate slot or server per mode.
- Size estimate: for a model with d_model = 4096, attention width 4096, d_ff = 12288 and 36 layers, a rank-1 adapter on o_proj and down_proj has (4096+4096) + (4096+12288) = 24,576 parameters per layer. That is about 0.88M parameters, or about 1.8 MB at F16.
- **Bias pitfall.** LoRA cannot change biases. For architectures with o_proj or down_proj output biases, an adapter-only edit leaves the bias's projection onto r. That projection is a constant vector added every token, so exact Arditi equivalence would need a bias edit too.
- **Embedding pitfall.** Following Heretic and skipping embeddings avoids needing a token-embedding LoRA, which llama.cpp support for is unverified.
- **Quantization pitfall.** Compute A = rᵀW from the *dequantized weights of the exact GGUF file* the adapter will be applied to, as heretic-gguf does. If A comes from FP16 weights but is applied over a Q4 base, the result is W_q − r rᵀW rather than (I − r rᵀ)W_q. That leaves a residual r rᵀ(W − W_q)x along the refusal direction, on the order of quantization error. Adapters are therefore model- and ideally quant-specific, which matches the "model-specific abliteration" product concept.
- **Norm-preserving pitfall.** Exact norm-preserving or MPOA results need rank > 1. Heretic uses a rank-3 approximation, and the exact delta is generally full-rank because per-row rescaling adds a (T − I)W term. If the platform requires rank-1, restrict to `none`/`pre` normalization and accept the possible quality difference. heretic-gguf suggests it is often immaterial; use its `verify` check.
- **Conversion pitfall.** Count tensors after any PEFT→GGUF LoRA conversion, because the converter has silently dropped targets before (issue #9065).

### Gaps
- No source states outright that a rank-1 LoRA is bit-exact versus merged abliteration in llama.cpp. LoRA compute precision (F16/F32 adapter tensors versus quantized base matmul) could introduce small numeric differences; this was not measured.
- Not verified:
  - Whether current llama.cpp applies LoRA to `token_embd` or to bias tensors.
  - Which current architectures (e.g., gpt-oss) have o_proj or down_proj biases.
  - The per-request LoRA latency overhead for a rank-1 adapter.
- I did not confirm from the official llama.cpp repo (only a mirror) that `/v1/chat/completions` accepts the `lora` field in the current build.
- No published measurement compares rank-1 `pre` against `full` norm-preserving quality across many models; heretic-gguf only suggests checking with `verify`.
