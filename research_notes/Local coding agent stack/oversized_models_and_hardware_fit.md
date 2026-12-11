# Running LLMs larger than VRAM on consumer laptops ("colibri" and alternatives) + hardware-aware model recommendation tooling — state as of 2026-12-11

Evidence labels: **[Primary]** = read directly on the project's own repo/docs/model card/API in this session; **[Vendor claim]** = self-reported by the model or tool author; **[3rd-party measured]** = independent write-up with stated hardware and flags; **[Anecdote]** = forum/user report; **[Search-summary]** = seen only in search-engine results/snippets, page not opened, verify before relying. All pages accessed 2026-12-11. Pages were read through an automated summarizing fetcher, so spot-check exact figures against the URLs before publishing. Target machine used for inferences: Windows 11 laptop, 8-core Ryzen, 16 GB RAM, RTX 3050 Laptop GPU with 4 GB VRAM (Ampere, sm_86), limited free disk.

## Q1. "colibri": identity, design, status, Windows support, speeds, API/LoRA hooks

### Takeaway
"colibri" is **JustVugg/colibri** by Vincenzo Fornaro. It is a pure-C MoE inference engine under Apache-2.0 that keeps hot experts in VRAM and warm ones in RAM, and streams cold ones from NVMe. It is very actively developed: v2.0.0 shipped on 6 Oct 2026 and v2.4.0 on 6 Dec 2026. Since v2.1.0 it reads GGUF files as published. It ships native Windows builds (CPU and Vulkan, plus a CUDA DLL for compute capability 8.0 and newer) and exposes OpenAI-compatible and Anthropic-compatible HTTP APIs with tool calling. It publishes measured speeds for Qwen3-Coder-30B-A3B, Qwen3.6-35B-A3B and Qwen4-35B-A3B. However, there is **no measured result for a 16 GB RAM / 4 GB VRAM laptop**, and **no LoRA or steering hooks are documented**.

### Cited Findings
**Identity and name collisions**
- Searching for the engine found the canonical repo JustVugg/colibri plus at least 8 GitHub copies with the same description (frankshearar, aswanth523, murtazayusuf, nirodg, Trevor0132, LionelColaso, shalakolee, 8b-is). M0dred/colibri uses an alternate tagline: "pure C, zero deps, experts streamed from disk. Tiny engine, immense model." All of these look like forks or mirrors. No unrelated LLM engine named colibri turned up. [Search-summary] — [JustVugg/colibri](https://github.com/JustVugg/colibri), [M0dred/colibri](https://github.com/M0dred/colibri), [aswanth523/colibri](https://github.com/aswanth523/colibri)
- Repo description: "A hierarchical inference engine for frontier MoE models: hot experts on the GPU (CUDA, Vulkan), warm ones in RAM, cold ones streamed from NVMe. Written in C, runs on the hardware you already own." [Primary] — [JustVugg/colibri](https://github.com/JustVugg/colibri)
- Author, license and language:
  - The README carries "Copyright 2026 Vincenzo Fornaro".
  - License is Apache-2.0. Each model keeps its own authors' license.
  - The engine is pure C, one file per model family over shared headers, with no BLAS.
  - Python is used only for setup, the launcher, converters and the API gateway.
  - The project started as a one-person effort on a 12-core laptop with 25 GB RAM.
  - [Primary] — [README](https://github.com/JustVugg/colibri)
- Activity shown on the GitHub page: about 55.8k stars, 6.7k forks, 6,924 commits, 100 open issues and 114 PRs. Treat these as approximate. [Primary] — [README](https://github.com/JustVugg/colibri)
- Release cadence. The release headers omit the year; the changelog references point to 2026. [Primary] — [colibri releases](https://github.com/JustVugg/colibri/releases)
  - **v2.0.0 (06 Oct):** Vulkan on every MoE engine, multiple concurrent conversations, Qwen3-Coder-30B-A3B on the qwen36 engine.
  - **v2.1.0 (31 Oct):** "GGUF support on every engine", CUDA chains.
  - **v2.2.0 (22 Nov):** hardware-aware `coli setup`, new chat UI.
  - **v2.3.0 (03 Dec):** faster streaming, per-request seed, `context_compaction: "auto"`.
  - **v2.4.0 (06 Dec):** Qwen4-35B-A3B on CUDA, Vulkan and CPU, plus "KV-plan fixes for smaller cards".
- v2.1.0 assets [Primary] — [colibri releases](https://github.com/JustVugg/colibri/releases):
  - `colibri-v2.1.0-windows-x86_64.zip` (includes Vulkan).
  - `colibri-v2.1.0-windows-x86_64-cuda.zip` (NVIDIA, compute 8.0+, unpacked over the Windows archive).
  - Linux tar.gz (with Vulkan), macOS arm64 (Metal), and `SHA256SUMS.txt`.

**Models and formats**
- Engines: 13 in total — 10 for language models, 1 image model and 2 decision models. [Primary] — [README](https://github.com/JustVugg/colibri)
  - Language-model families: GLM-5.2/5.3 (also Mistral-Large-4), GLM-5.3-Flash, Inkling, Kimi K3/K3.1 Pro, DeepSeek V4 Flash / V4.1 Flash, MiMo-V2.6 Flash/Pro, Qwen3.8-Flash-Next (also Qwen4-35B-A3B), Qwen3.6 (also Qwen3-Coder, dense Qwen3.8-27B, LFM3-VL and others), and OLMoE.
  - Image model: Qwen-Image-2.1, "for non-commercial use only".
- Formats [Primary] — [README](https://github.com/JustVugg/colibri):
  - **Own int4 container:** built with `coli convert` from FP8 releases. The group-scaled gs64 variant is recommended; older per-row int4 mirrors "measure about 9 points worse" and were linked to "the looping answers of #455".
  - **GGUF:** imported with `coli import`. "Nothing is converted or quantized again." Covers IQ1_S through Q8_0, F16, BF16 and MXFP4.
  - **Safetensors:** read directly, including fp8.

**How it works**
- Mechanisms [Primary] — [README](https://github.com/JustVugg/colibri):
  - **Tiers:** hot experts in VRAM, warm in RAM, cold on NVMe. Routed experts are "read when the router asks for them".
  - **Caching:** a per-layer LRU cache plus a pinned hot set learned from usage (`.coli_usage`).
  - **Disk reads:** each expert's three matrices are read with a single `pread`, and a loader pool fetches missing experts during compute. Optional O_DIRECT (`DIRECT=1`).
  - **Prefetch:** a router-lookahead thread. GLM-5.2 routing is "71.6% predictable one layer ahead".
  - **Second SSD:** `COLI_MODEL_MIRROR` gave +37.5% decode with two NVMe drives.
  - **Speculation:** MTP heads and prompt lookup, with a gate that turns drafting off when it doesn't pay.
  - **Experimental:** a compressed expert tier (`COLI_ANS`, DietGPU).
- Backends: "Every engine runs on the CPU with nothing else installed". CUDA is supported. Vulkan works with "any GPU with a Vulkan 1.2 driver" (`COLI_VULKAN=1`). Metal covers Apple Silicon. [Primary] — [README](https://github.com/JustVugg/colibri)
- Self-declared caveats [Primary] — [README](https://github.com/JustVugg/colibri):
  - On GPU, "a long answer can drift from the CPU's by a word".
  - The Resizable-BAR fallback "has not been measured on a card without Resizable BAR".
  - The Vulkan discrete-GPU chain was measured on one card only (RTX PRO 4000).

**Server, API and tooling**
- Endpoints and tool calling [Primary] — [README](https://github.com/JustVugg/colibri), [releases](https://github.com/JustVugg/colibri/releases):
  - OpenAI-compatible `/v1/chat/completions`, `/v1/completions` and `/v1/models`, with streaming, stop sequences and logprobs.
  - Anthropic-compatible `/v1/messages`; `stop_sequences` and `count_tokens` added in v2.2.0.
  - `coli serve --kv-slots N` holds up to 16 conversations.
  - Tool calling works "on every chat engine except Inkling and OLMoE".
  - `tool_choice` naming a function is honored on Qwen3.6/3.8 (v2.2.0).
  - For `"strict": true` tools, omitted nullable parameters are filled with null (v2.3.0).
  - Qwen4 uses "XML tool calls" (v2.4.0).
- CLI commands [Primary] — [README](https://github.com/JustVugg/colibri), [releases](https://github.com/JustVugg/colibri/releases):
  - `coli setup` "measures the machine and picks a model" (v2.2.0). Since v2.3.0 it "no longer promises a slow laptop CPU the speed of its RAM".
  - `coli doctor` is a "read-only check: is everything ready?"
  - `coli plan` shows where the model will live.
  - `coli tune` measures the fastest safe settings.
  - `coli chat` and `coli serve`.
- **LoRA adapters, steering vectors and activation hooks are not mentioned** in the README or in the v2.0–v2.4 release notes that were read. [Primary, absence] — [README](https://github.com/JustVugg/colibri), [releases](https://github.com/JustVugg/colibri/releases)

**Windows**
- Install and run (native, "no WSL") [Primary] — [docs/windows.md](https://github.com/JustVugg/colibri/blob/main/docs/windows.md):
  - The release archive runs via `coli.cmd`.
  - A repo ZIP runs `START-HERE.bat`. It "checks for Python (and offers to install it with winget)", detects hardware, recommends a model, fetches an engine, downloads the model with resume, and opens chat.
  - The launcher needs Python 3 on PATH; the engines need nothing else.
- Build and CUDA support [Primary] — [docs/windows.md](https://github.com/JustVugg/colibri/blob/main/docs/windows.md):
  - The engine is compiled with MinGW-w64 gcc ("MSVC can't").
  - The CUDA and HIP DLLs are built with nvcc/hipcc using the MSVC host compiler.
  - The packaged CUDA build covers "an RTX 30, 40 or 50 series card (compute capability 8.0 and newer)" and needs "only an NVIDIA driver for CUDA 12".
- Validated systems: Windows 11 24H2 with RTX 5080 and 128 GB RAM, and (2026-08-11 addendum) a ThinkPad P16v laptop with an RTX 2000 Ada 8 GB. RAM guidance: "16 GB minimum, more = bigger expert cache = faster." [Primary] — [docs/windows.md](https://github.com/JustVugg/colibri/blob/main/docs/windows.md)
- Windows pitfalls listed by the project [Primary] — [docs/windows.md](https://github.com/JustVugg/colibri/blob/main/docs/windows.md):
  - Smart App Control blocks self-compiled binaries, and "SAC is one-way".
  - The Windows Store `python` alias is a common trap.
  - The reference frontier-model run was "Disk-bound": about 65% of wall time went to expert disk reads at about 25% expert residency (int4 model of roughly 400 GB).
  - AMD iGPU HIP-reported memory "did not track the firmware shared-memory setting".
  - Under WSL, `/mnt/c` is "many times slower".

**Measured speeds** [Vendor claim] — [README](https://github.com/JustVugg/colibri)

The README's test machines:

| ID | Machine |
|---|---|
| A | Ryzen 7 PRO 8700GE desktop, 8 cores, 61–64 GB RAM, Radeon 780M iGPU |
| B | i7-1355U laptop with Iris Xe |
| C | RTX 3070 8 GB in a Threadripper 3945WX box |
| D | i5-13500, 62 GB RAM, RTX PRO 4000 Blackwell 24 GB |

| Model / quant | RAM (min / rec) | Decode speed (tok/s) |
|---|---|---|
| Qwen3-Coder-30B-A3B UD-Q4_K_XL | 8 / 18 GB | CPU 26.1–27.5 (A); CUDA 123.9–124.8 and Vulkan 107.5–109.0 (D) |
| Qwen3-Coder-30B-A3B UD-Q3_K_XL | 7 / 15 GB | CPU 28.9–30.4 (A) |
| Qwen3.6-35B-A3B | 10 / 20 GB | CPU 6.0 and Vulkan iGPU 9.9 (A); CUDA 30.0 (C, 8 GB VRAM); Iris Xe laptop: CPU 2.1, Vulkan 1.7–1.9 (B) |
| Qwen3.6-35B-A3B UD-Q4_K_M | — | CUDA 104.8 / Vulkan 92.9 / CPU 13.9 (D) |
| Qwen4-35B-A3B UD-Q4_K_XL | 10 / 28 GB | CUDA 78–106, Vulkan 61–65, CPU 9.6–13 (D) |
| Qwen4-35B-A3B IQ3_XXS | 8 / 18 GB | CUDA 105–132, Vulkan 79–80 |

- On machine A, a 512-token prompt for Qwen3.6-35B-A3B took 35.7 s on CPU versus 9.5 s with the Vulkan tier.
- Frontier-model floor: GLM-5.2 runs at "0.05-0.1 tok/s cold, the honest floor" on the 25 GB origin laptop, and 1.83 tok/s on a 128 GB Ryzen AI Max+ 395. DeepSeek V4 Flash runs at 0.93 tok/s with 32 GB RAM on CPU only.
- The CPU figures for Qwen3.6-35B-A3B (6.0) and Qwen3-Coder-30B-A3B (26–30) on the same machine A differ a lot. They come from different README sections and possibly different versions, so they are not directly comparable.

### Inferences
- The brief we were given ("C engine that runs ~30B-class MoE on 16 GB laptops with SSD/expert streaming") matches colibri in spirit. However, the 16 GB claim rests on RAM *minimums*: 7–8 GB for Qwen3-Coder-30B-A3B at Q3/Q4, and the Windows doc's "16 GB minimum". It is not backed by a measured 16 GB laptop run. The only laptop row (i7-1355U, Iris Xe) is about 2 tok/s for Qwen3.6-35B-A3B.
- The RTX 3050 Laptop GPU (sm_86) should qualify for the packaged CUDA DLL under the "compute capability 8.0 and newer" rule. No 4 GB card appears among the tested configurations. v2.4.0's "KV-plan fixes for smaller cards" suggests small-VRAM work is ongoing.
- Fit for our product:
  - **Attractive as an optional backend:** Apache-2.0, an OpenAI-compatible server with tool calls, `doctor`/`plan`/`tune`/`setup` commands, and a Windows archive.
  - **Risky as the beginner default:**
    - Major version 2 only arrived in Oct 2026, and there were five releases in about two months.
    - The launcher depends on Python.
    - Engines are built with MinGW.
    - There is no documented LoRA or steering support, and GPU output can drift from CPU output.
- The SSD-streaming tier matters most for models larger than RAM (frontier MoEs). For a 30–35B-A3B model on 16 GB, the advantage over llama.cpp's mmap paging is unmeasured.

### Gaps
- No independent (non-author) colibri vs llama.cpp benchmark on identical hardware was found.
- No colibri measurement exists on 16 GB RAM / 4 GB VRAM or on an RTX 3050 Laptop.
- LoRA/steering: absent from the README and release notes; issues and PRs were not searched.
- The LICENSE file itself was not opened; the license is taken from the README text.
- Release years are not printed in the release headers; 2026 is inferred from the changelog.

## Q2. Alternatives for oversized models: mechanisms, status, measured speeds

### Takeaway
Mainline llama.cpp is still the most practical path for a Windows laptop with 4 GB VRAM. It has several relevant features:
- **Automatic fit, on by default** (`--fit on`, 1024 MiB margin per device; context can be cut down to a 4096 minimum).
- **MoE expert offload** (`--cpu-moe`, `--n-cpu-moe`, `-ot`).
- **Load modes:** mmap, mlock and DirectIO.
- **KV-cache quantization.**
- **A VRAM "MoE cache" for hot experts**, new in Oct–Nov 2026.

A third-party test of a 4 GB GTX 1650 with 32 GB RAM measured about **20 tok/s decode but only about 65 tok/s prefill** on Qwen3.6-35B-A3B Q4.

The other options each fall short for this target:
- ktransformers is Linux/server-oriented.
- ik_llama.cpp is a fork whose advantage is disputed.
- flash-moe is Apple-only.
- Edge0 and FlashMoE are research prototypes.
- PowerInfer is dormant as of 2024.
- AirLLM's layer-by-layer loading is too slow for interactive agents (that last point is an inference).

### Cited Findings
**llama.cpp (mainline): flags and defaults, from the current llama-server README** [Primary] — [llama.cpp server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)

| Flag | Description (quoted) | Default |
|---|---|---|
| `-fit, --fit [on\|off]` | "whether to adjust unset arguments to fit in device memory" | `on` |
| `-fitt, --fit-target` | free-memory margin per device | 1024 MiB |
| `-fitc, --fit-ctx N` | "minimum ctx size that can be set by --fit option" | 4096 |
| `-ngl` | "either an exact number, 'auto', or 'all'" | `auto` |
| `-cmoe, --cpu-moe` | "keep all Mixture of Experts (MoE) weights in the CPU" | — |
| `-ncmoe, --n-cpu-moe N` | keep the MoE weights "of the first N layers in the CPU" | — |
| `-ot, --override-tensor` | `<pattern>=<buffer type>` | — |
| `-ctk` / `-ctv` | KV cache data types for K and V | `f16` |
| `-fa` | Flash Attention on/off/auto | `auto` |
| `-c` | context size; 0 = loaded from model | `0` |
| `--list-devices` | "print list of available devices and exit" | — |
| `--jinja` | Jinja chat templates | enabled |
| `-lm, --load-mode` | `auto` ("mmap, unless a device does not support it"), `none`, `mmap`, `mlock`, `mmap+mlock`, `dio` ("use DirectIO if available") | `auto` |

- A draft-model variant `--n-cpu-moe-draft` also exists.
- **`llama-fit-params`** "prints the CLI arguments corresponding to these adjustments to stdout". [Primary] — [tools/fit-params/README.md](https://github.com/ggml-org/llama.cpp/blob/master/tools/fit-params/README.md). Its worked example on an RTX 4090 (24 GB):
  - Projected memory use was 61,807 MiB.
  - Context was reduced from 40960 to 4096 ("need 3456 MiB less memory").
  - 48 layers went on the GPU, with the expert FFN tensors of blocks 14–47 overridden to CPU via `-ot`.
  - Fitting took about 1.15 s.
- Background on fit [Search-summary]:
  - Fit came from PR #16653, which "automatically set[s] parameters not set by the user in such a way that maximizes GPU utilization" — [PR #16653 overview](https://app.semanticdiff.com/gh/ggml-org/llama.cpp/pull/16653/overview).
  - `llama_params_fit` is not implemented for SPLIT_MODE_TENSOR.
  - One `--fit-target` value is suboptimal on mixed multi-GPU setups — [issue #18390](https://github.com/ggml-org/llama.cpp/issues/18390).
- Rust bindings expose fit [Search-summary]:
  - `rig-llama-cpp` FitParams "determines optimal n_gpu_layers, tensor_split, and tensor_buft_overrides based on available VRAM" — [docs.rs rig-llama-cpp](https://docs.rs/rig-llama-cpp/0.1.4/rig_llama_cpp/struct.FitParams.html).
  - `llama-cpp-2` exposes model params — [docs.rs llama-cpp-2](https://docs.rs/llama-cpp-2/latest/llama_cpp_2/model/params/struct.LlamaModelParams.html).
- **MoE cache (late 2026):** keeps recently used experts in spare VRAM. [3rd-party measured, single model/quant/card; the tuned arm was not pre-registered] — [InsiderLLM, 2026-11-25](https://insiderllm.com/guides/llama-cpp-moe-cache-rtx-3060/)
  - Flags and tooling: `--moe-cache-mib` (PR #29887, Oct 2026), `--moe-cache-cpu-share` (PR #30966, Nov 2026, sends a fraction of misses to the CPU), and a tuner script `scripts/moe-cache-tune.py`.
  - Test setup: RTX 3060 12 GB, i7-7700, 32 GB DDR4-2133, Qwen3.6-35B-A3B UD-Q4_K_M, llama.cpp v1.0.0 (b12359).

    | Configuration | Decode |
    |---|---|
    | Baseline `-ncmoe 24` | 37.53 tok/s |
    | Tuned: `-ncmoe 27 --moe-cache-mib 2432 --moe-cache-cpu-share 0.8` | 55.67 tok/s (1.48×) |

  - The tuner crashed on the author's first attempt with a CUDA out-of-memory error. As of Nov 23 there was no issue filed and no fix.
- **Closest measurement to our target (4 GB VRAM)** [3rd-party measured, author-run; Linux, not Windows] — [InsiderLLM, 2026-09-11](https://insiderllm.com/guides/qwen3-6-35b-a3b-gtx-1650-4gb-vs-rtx-3060/)
  - Hardware: GTX 1650 4 GB (3,714 MiB usable), i7-7700 (4 cores / 8 threads), 31 GB usable DDR4-2133 dual-channel, Ubuntu 24.04 headless, llama.cpp CUDA build.
  - Model: Qwen3.6-35B-A3B UD-Q4_K_M, a 22.1 GB file.

    | Configuration | Decode tok/s (depth 0 / 4K) | Server prefill | Peak VRAM |
    |---|---|---|---|
    | GTX 1650, `-ngl 99 -ncmoe 40 -fa on -c 4096` | 20.22 / 19.76 | 65.0 tok/s | 2,701 MiB |
    | GTX 1650, `-ncmoe 38` | 20.63 | 66 tok/s | 3,665 MiB |
    | RTX 3060 12 GB, `-ncmoe 40` (same box) | 28.12 | 242.1 tok/s | — |
    | RTX 3060 12 GB, `-ncmoe 24` (same box) | 38.55 | 365.0 tok/s | — |

  - `-ncmoe 37` on the GTX 1650 failed with a CUDA out-of-memory error.
  - Process memory (RSS) was 21.4 GB, with zero disk reads during decode.
  - `--load-mode none` gave about the same decode speed but raised load time from 4.7 s to 27.7 s.
- gpt-oss-20b on low VRAM: no measured 4 GB result was found. An estimate site gives about 4.0 tok/s on an RTX 4050 Laptop 6 GB at Q4_K_M, with time-to-first-token around 48 s. This is an estimate, not a measurement. [Search-summary] — [willitrunai](https://willitrunai.com/can-run/gpt-oss-20b-on-rtx-4050-laptop-6gb)
- **KV-cache quantization quality** (default is f16):
  - A community KL-divergence test finds q8_0 is not lossless for every model [3rd-party measured] — [localbench Substack](https://localbench.substack.com/p/kv-cache-quantization-benchmark):
    - Both Qwen models stayed below KL 0.04 at q8_0.
    - Gemma 4 31B reached KL 0.108 at q8_0.
    - Gemma 4 26B-A4B reached KL 0.377 at q8_0, and KL 1.088 with 68.0% top-1 agreement at q4_0.
  - A llama.cpp issue reports q4_0 KV giving token-identical output to f16 on hybrid Qwen3.5 (small, self-reported test) [Anecdote] — [llama.cpp #21385](https://github.com/ggml-org/llama.cpp/issues/21385).
  - Academic reference point: QuaRot reports at most 0.21 perplexity loss down to 3-bit KV. That method uses rotations and is not llama.cpp's q4_0 — [QuaRot](https://arxiv.org/pdf/2404.00456).
- Hybrid-attention models shrink the KV-cache problem. Qwen3.6-35B-A3B's layout is "10 × (3 × (Gated DeltaNet → MoE) → 1 × (Gated Attention → MoE))". Only 10 of its 40 layers use full attention, with 2 KV heads and head dimension 256. Context is 262,144 tokens natively. [Primary] — [Qwen3.6-35B-A3B card](https://huggingface.co/Qwen/Qwen3.6-35B-A3B)

**ik_llama.cpp**
- Described as "a fork of an older version of mainline llama.cpp designed around improved CPU/CUDA hybrid performance and new SOTA GGUF quant types". [Search-summary] — [HF blog (Doctor-Shotgun) MoE offload guide](https://huggingface.co/blog/Doctor-Shotgun/llamacpp-moe-offload-guide)
- A llama.cpp issue cites the fork's own claim of about 1.9× faster MoE inference (fused MoE ops, AVX-512). [Search-summary] — [llama.cpp #19480](https://github.com/ggml-org/llama.cpp/issues/19480)
- Anecdotes conflict [Anecdote] — [prismix](https://prismix.dev/news/e4e56defb532), [ik_llama.cpp discussion #164](https://github.com/ikawrakow/ik_llama.cpp/discussions/164):
  - One r/LocalLLaMA thread favors ik_llama.cpp for hybrid Qwen3 MoE.
  - Another user reports that mainline "easily beats it" on a hybrid multi-GPU rig.
- Some users report problems with `--cpu-moe`, `--n-cpu-moe` or `-ot` in ik_llama.cpp. [Search-summary]

**ktransformers (kvcache-ai)**
- Integrated into SGLang as a hybrid CPU/GPU MoE backend: GPU tensor parallelism plus CPU/GPU hybrid expert parallelism, using AMX-optimized CPU kernels (kt-kernel). This is an Oct 2025 post, and its benchmarks used AMX Xeons. [Primary-ish] — [LMSYS blog 2025-10-22](https://lmsys.org/blog/2025-10-22-KTransformers), [sglang #11425](https://github.com/sgl-project/sglang/issues/11425)
- 2026 changelog items [Search-summary] — [ktransformers GitHub](https://github.com/kvcache-ai/ktransformers), [kt-kernel PyPI](https://pypi.org/project/kt-kernel/0.6.1/):
  - AVX2-only CPU inference (Mar 2026).
  - Day-0 support for GLM-5, Kimi-K2.5, MiniMax-M2.5/M3 and GLM-5.2, plus LoRA serving for Qwen3.5 MoE (Jun 2026).
  - Hot experts on GPU, cold experts on CPU.
  - Installed with `pip install kt-kernel sglang-kt`.
- An OSDI '26 paper on CPU–GPU hybrid MoE inference for local deployment reports a native FP8 CPU kernel with 4–5× lower CPU latency. Its relation to ktransformers is unclear. [Search-summary] — [OSDI '26 PDF](https://www.usenix.org/system/files/osdi26-wang-wenxin.pdf)

**PowerInfer / PowerInfer-2**
- PowerInfer (Dec 2023) serves models on consumer GPUs by exploiting activation sparsity — [arXiv 2312.12456](https://arxiv.org/pdf/2312.12456).
- PowerInfer-2 (Jun 2024) is "the first system to serve a 47B LLM on a smartphone, achieving 11.68 tokens/s". It added about 12K lines of C++ to PowerInfer and relies on sparse activation — [arXiv 2406.06282](https://arxiv.org/pdf/2406.06282).
- No 2026 release or status was found. [Search-summary of paper abstracts]

**AirLLM**
- Layer-by-layer loading: weights are preprocessed so each transformer layer loads independently, and only one layer sits on the GPU at a time. [Search-summary; from PyPI and a SourceForge mirror, not the official repo] — [airllm PyPI](https://pypi.org/project/airllm/3.1.0/), [SourceForge mirror](https://sourceforge.net/projects/airllm.mirror/)
- Listed 2026 entries: v3.0 with FP8 support (Jun 2026) and Kimi K3 support (Jul 2026). Same sources and label.

**SSD-streaming MoE engines and research (2023–2026)**
- **flash-moe family (Apple Silicon / Metal only)** [Search-summary; vendor claims]:
  - fiveangle/flash-moe is a "pure C/Metal" engine running Qwen3.5-397B-A17B on a 48 GB MacBook Pro at "4.4+ tokens/second". It reads experts from NVMe with parallel `pread()` — [fiveangle/flash-moe](https://github.com/fiveangle/flash-moe).
  - tayoun/flash-moe runs Qwen3.5-35B-A3B at "10+ tok/s on a $600 Mac mini" — [tayoun/flash-moe](https://github.com/tayoun/flash-moe).
  - The original is credited as danveloper/flash-moe — [omlx issue #986](https://github.com/jundot/omlx/issues/986).
- **FlashMoE** (academic, Jan 2026) uses ML-based cache replacement for SSD-offloaded experts on edge devices. [Search-summary] — [arXiv 2601.17063](https://arxiv.org/abs/2601.17063v1)
- **Edge0** (Sep 2026) [Primary abstract; vendor claim; the code-release claim gives no URL or license in the abstract] — [arXiv 2609.18063](https://arxiv.org/abs/2609.18063):
  - Starting point: "Naive offloading to SSD does not help on its own".
  - Method: a per-layer "prerouter" predicts the next layer's routing one token ahead, and that prediction is used as the actual routing. A recovery LoRA restores quality.
  - Result: "On a single 24GB machine, Edge0 serves a 35B MoE at 20tok/s inside 3GiB of peak active memory". Quality is "within a few points" of the fp16 teacher.
- **SGLang "SSD Expert Pack"** runs DeepSeek-V4-Flash on consumer NVIDIA hardware (Aug 2026). [Search-summary; not opened] — [LMSYS blog 2026-08-29](https://lmsys.org/blog/2026-08-29-sglang-ssd-expert-pack/)
- **Energy caution:** "SSD Offloading for LLM Mixture-of-Experts Weights Considered Harmful in Energy Efficiency" (Aug 2025). [Title only] — [arXiv 2508.06978](https://arxiv.org/html/2508.06978v1)
- **Apple "LLM in a flash"** (Dec 2023) keeps weights in flash and loads them on demand. [Not re-opened this session] — [arXiv 2312.11514](https://arxiv.org/abs/2312.11514)

### Inferences
- **Our 16 GB / 4 GB target:**
  - Qwen3.6-35B-A3B Q4 (22.1 GB) exceeds RAM plus VRAM. With mmap, experts would page from SSD on every token, so expect far below the GTX 1650's 20 tok/s (that box had 32 GB RAM and zero disk reads).
  - Realistic options:
    - 30–35B-A3B models at Q3/IQ3 class. colibri lists Qwen3-Coder-30B-A3B UD-Q3_K_XL at 7 GB minimum and 15 GB recommended RAM.
    - gpt-oss-20b in MXFP4, which "can run within 16GB of memory".
- **Prefill is the hidden agent bottleneck on 4 GB cards.**
  - At about 65 tok/s prefill, a 10K-token system prompt plus tool schemas takes roughly 2.5 minutes before the first output token.
  - The platform must therefore keep the server warm, reuse prefix/KV caches, and keep tool schemas small.
  - Supporting observation: arXiv 2610.34241 saw a median cold-prefix time-to-first-token of about 69.4 s, versus 2.8 s for high-reuse requests — [arXiv 2610.34241](https://arxiv.org/abs/2610.34241).
- Hybrid CPU+GPU MoE decode is bound by RAM bandwidth. An 8-core Ryzen laptop with dual-channel DDR5 should match or beat the i7-7700 / DDR4-2133 box, provided the model fits in RAM. Single-channel laptops will be slower.
- Suggested app defaults:
  - Keep `--fit on`.
  - Raise `--fit-target` on laptops, where the desktop and other apps share VRAM.
  - Set `--fit-ctx` to the agent's minimum useful context (e.g. 16–32K) so fit does not silently drop to 4096.
  - Use `-ctk q8_0 -ctv q8_0` as the safe KV option, and validate per model family, especially Gemma.
  - Derive `--n-cpu-moe` from `llama-fit-params` output, then confirm with llama-bench.
- All measured llama.cpp data above is from Linux. On Windows, usable VRAM after WDDM and desktop overhead is likely lower; this is unmeasured.

### Gaps
- No measured gpt-oss-20b or Qwen3-Coder-30B-A3B result was found on exactly 4 GB VRAM + 16 GB RAM, nor on any Windows laptop.
- ktransformers' Windows support and license were not verified. ik_llama.cpp's license and Windows builds were not verified.
- No official llama.cpp perplexity or KL table for `-ctk`/`-ctv` was found.
- No real-world AirLLM tokens/s figures and no PowerInfer 2026 maintenance status were found.
- Windows behavior of `--load-mode dio` and mmap paging was not found in any source.

## Q3. Hardware-aware recommendation tools and data sources (library/CLI usability, licenses)

### Takeaway
There are two permissively licensed building blocks we could embed:
- **llmfit** (MIT, Rust). It detects hardware, holds a model database, and scores fit and speed. It offers `recommend --json`, an HTTP `serve` mode, and installs via winget or scoop.
- **gguf-parser-go** (MIT, Go library and CLI). It reads GGUF metadata from HF, ModelScope, Ollama or a URL without downloading the full file. It estimates RAM/VRAM per offload level and maximum tok/s from device FLOPS and bandwidth, within about 100 MiB of actual usage.

Other sources of fit information:
- **Hugging Face Hub** has a per-quant "Hardware compatibility" panel. It is UI-only, but the underlying data is in the API: GGUF metadata and users' declared hardware.
- **llama.cpp** has `--list-devices`, a default-on `--fit`, and `llama-fit-params`, which is the most authoritative planner for a given runtime build.
- **LM Studio** has `lms load --estimate-only`.
- **Web calculators** exist but are estimate-only.

### Cited Findings
**llmfit**
- AlexsJones/llmfit is MIT-licensed and written in Rust. It "inspects your CPU, system RAM, GPU(s), VRAM, and accelerator configuration", covering "NVIDIA CUDA, Apple Silicon, AMD ROCm, Intel OneAPI", including unified memory. It runs on macOS, Linux and Windows x86_64. [Primary] — [llmfit README](https://raw.githubusercontent.com/AlexsJones/llmfit/HEAD/README.md)
- Scoring [Primary] — [llmfit README](https://raw.githubusercontent.com/AlexsJones/llmfit/HEAD/README.md):
  - Each model is scored on memory fit, estimated speed, quality and context.
  - Speed estimates use "a memory-bandwidth model grounded in runtime sampling and real community measurements".
  - It handles GGUF, AWQ, GPTQ and EXL2, plus MoE architectures and dynamic quantization selection.
  - The database covers "Hundreds of models & providers".
  - Runtime providers: Ollama, llama.cpp, MLX, Docker Model Runner, LM Studio.
- Commands [Primary] — [llmfit README](https://raw.githubusercontent.com/AlexsJones/llmfit/HEAD/README.md):
  - `llmfit` opens the TUI.
  - `recommend [--json]`, `fit [--show-incompatible]`, `info "<model>"`, `bench [--share]`, `doctor`.
  - `storage --keep 3 --selection largest --json`.
  - `serve --host 0.0.0.0 --port 8787` exposes an HTTP API (`/api/v1/system`, `/api/v1/models`, `/health`).
  - `cluster init/status` (Ray/vLLM).
- Installation [Primary] — [llmfit README](https://raw.githubusercontent.com/AlexsJones/llmfit/HEAD/README.md):
  - `winget install --exact --id AlexsJones.llmfit` or `scoop install llmfit`.
  - Also Homebrew, MacPorts, `uv tool install -U llmfit`, Docker (`ghcr.io/alexsjones/llmfit`), and GitHub Releases.
- Versions: the README references v1.1.19. docs.rs showed versions up to 1.1.15 at index time. [Primary / Search-summary] — [docs.rs llmfit](https://docs.rs/crate/llmfit)
- Independent caveat: "LLMfit scores based on hardware profiles and a model database, not by actually running models", so its speeds are estimates. [3rd-party] — [Better Stack guide](https://betterstack.com/community/guides/ai/llmfit-llm/)

**gguf-parser-go (GPUStack)**
- Basics [Primary] — [gguf-parser-go](https://github.com/gpustack/gguf-parser-go):
  - MIT-licensed, written in Go, and importable as a Go package via pkg.go.dev.
  - Purpose: "Review/Check GGUF files and estimate the memory usage and maximum tokens per second".
  - Sources: local files, remote URLs, Hugging Face (`--hf-repo`/`--hf-file`), ModelScope, and the Ollama library.
  - Remote reads: it "uses chunking reading to parse the metadata of remote GGUF file".
- Estimation features [Primary] — [gguf-parser-go](https://github.com/gpustack/gguf-parser-go):
  - Output tables give RAM and VRAM (UMA/NONUMA columns) by number of offloaded layers.
  - Relevant flags: `--estimate`, `--in-short`, `-c/--ctx-size` (defaults to model metadata), `--gpu-layers`, `--gpu-layers-step`, `--flash-attention`, `--no-mmap`, `--lora-url`, `--control-vector`, `--rpc`, `--tensor-split`.
  - `--device-metric "224GFLOPS;819.2GBps"` estimates maximum TPS using an "LLM inference speed of light" model.
- Accuracy and limits: "The evaluation results of GGUF Parser usually deviate from the actual usage by about 100MiB." It cannot resolve llama.cpp's `-1` (auto) offload. [Primary] — [gguf-parser-go](https://github.com/gpustack/gguf-parser-go)

**Hugging Face Hub**
- Hardware compatibility [Primary] — [HF Hub docs: Hardware](https://huggingface.co/docs/hub/hardware):
  - Users declare GPU, CPU or Apple Silicon, with provider, model, memory (VRAM, RAM or unified memory) and unit count.
  - "On model pages that offer GGUF or MLX files, a Hardware compatibility panel estimates whether each quantization will run on your saved hardware".
- User hardware via API [Primary] — [HF Hub docs: Hardware](https://huggingface.co/docs/hub/hardware):
  - `GET https://huggingface.co/api/users/{username}/overview` returns `hardwareItems`, each with `sku` [type, provider, model], `mem` (GB), `num` and `isPrimary`.
  - OAuth `userinfo` includes `hardwareItems` when the app has the `profile` scope.
  - Both are omitted if the user's hardware is private.
  - The docs also link a "Local Agents with llama.cpp" guide for building a coding agent on your own hardware.
- **GGUF metadata via the model API.** `GET https://huggingface.co/api/models/unsloth/Qwen3.6-35B-A3B-GGUF?expand[]=gguf` returned a `gguf` object with these fields [Primary] — [HF API response](https://huggingface.co/api/models/unsloth/Qwen3.6-35B-A3B-GGUF?expand[]=gguf&expand[]=siblings&expand[]=usedStorage):
  - `total`: 34660610688 (parameter count).
  - `architecture`: "qwen35moe".
  - `context_length`: 262144.
  - `quantize_imatrix_file`, `chat_template`, `bos_token`, `eos_token`.
  - `totalFileSize`: 21706144736. Its meaning is not documented in what was read.
  - With this expand, `siblings` held only `rfilename` (no sizes), and `usedStorage` was 792,939,280,576 bytes.
- Model pages accept a hardware query parameter, for example `?hardware=a100-80gb`. [Search result URL] — [example](https://huggingface.co/Qwen/Qwen3.6-35B-A3B?hardware=a100-80gb&)
- HF docs say "LM Studio highlights the recommended choice for your hardware and indicates which options are supported". Local apps are enabled in the Local Apps settings. [Search-summary] — [HF docs: LM Studio](https://huggingface.co/docs/hub/lmstudio), [HF docs: Local Apps](https://huggingface.co/docs/hub/local-apps)

**LM Studio**
- `lms load --estimate-only <model_key>` prints a memory estimate and exits without loading. `--gpu max` offloads everything; `--gpu 0.5` offloads partially. Example output from the release notes (version not pinned): "Estimated GPU Memory: 65.68 GB Estimated Total Memory: 65.68 GB". Users can override the guardrails. [Search-summary] — [LM Studio CLI `lms load` docs](https://lmstudio.ai/docs/cli/load)
- One user found the estimate "much too high" against about 11.5 GB actually used under llama.cpp. [Anecdote] — [lms issue #499](https://github.com/lmstudio-ai/lms/issues/499)
- A forum post said `--n-cpu-moe` was not exposed in LM Studio. The post is undated and may be outdated. [Anecdote] — [habr comments](https://habr.com/en/articles/938036/comments)

**Runtime built-ins**
- llama.cpp: `--list-devices`, `--fit` (default on) with `--fit-target` and `--fit-ctx`, and `llama-fit-params` (see Q2). [Primary] — [server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md), [fit-params README](https://github.com/ggml-org/llama.cpp/blob/master/tools/fit-params/README.md)
- colibri: `coli setup` (hardware-aware model pick), `coli plan`, `coli tune` and `coli doctor` (see Q1). [Primary] — [colibri](https://github.com/JustVugg/colibri)

**"Can I run it"-style web calculators (web-only, estimates; no library or API found)**
- willitrunai.com, for example "approximately 4.0 tokens per second" for gpt-oss-20b on an RTX 4050 Laptop 6 GB — [willitrunai](https://willitrunai.com/can-run/gpt-oss-20b-on-rtx-4050-laptop-6gb).
- Others: [llmhardware.io](https://llmhardware.io/guides/moe-hybrid-gpu-cpu-offloading-guide), [llmconfigurator.com](https://llmconfigurator.com/en/upgrade/rtx-5080-16gb/to-run-qwen3-30b-a3b), [apxml.com](https://apxml.com/models/qwen3-30b-a3b), [llmrun.dev](https://llmrun.dev/model/openai-gpt-oss-20b?hw=g.rtx-4090-laptop). [Search-summary]

### Inferences
- Suggested architecture for onboarding:
  1. Pre-screen candidate GGUFs remotely, without downloading, using HF `expand[]=gguf` metadata plus file sizes, or gguf-parser-go (as a sidecar binary or a port of its logic).
  2. Plan the exact runtime configuration with llama.cpp's `llama_params_fit` / `llama-fit-params` for the bundled build. This is the ground truth for that version.
  3. Confirm with a 20–60 s llama-bench run (or colibri `coli tune`) before declaring the setup "good".
- llmfit's MIT license allows reusing its model database and scoring ideas. Calling `llmfit recommend --json` as an optional subprocess is low-effort. It should not be the sole authority, because its results are estimates.
- The HF hardware-compatibility verdict per quant has no documented API, so it has to be reimplemented. The HF hardware API is only useful if the user signs in with HF, and it is optional.
- gguf-parser-go and llmfit may lag llama.cpp's 2026 features (MoE cache, default fit, `--n-cpu-moe`). Parity needs checking.

### Gaps
- llmfit internals (docs/how-it-works.md, model DB size and source, MoE offload modeling) were not read. It is also unclear whether the crate offers a stable library API.
- gguf-parser-go's JSON output flag, its awareness of MoE and `-ot`, and its latest release date were not verified.
- HF per-file sizes via `?blobs=true` or `/api/models/{repo}/tree/main` were not verified in this session.
- The exact wording of LM Studio's in-app fit badges, and the licenses of LM Studio and `lms`, were not verified.
- The llama.cpp `--list-devices` output format (whether it shows free/total MiB per device) was not verified.

## Q4. Best late-2026 small/medium open-weight coding models with tool calling for 4–24 GB VRAM

### Takeaway
As of Dec 2026, the strongest agentic coders a single consumer machine can hold are the 30–35B total / 3B active MoE models:
- **Qwen3.6-35B-A3B:** Apache-2.0, 262K context, vendor-reported SWE-bench Verified 73.4 and Terminal-Bench 2.0 51.5.
- **Qwen4-35B-A3B:** Apache-2.0, 1M context, released about 3–4 Dec 2026. No SWE-bench Verified score has been published yet.
- **Qwen3-Coder-30B-A3B:** about 64% SWE-bench Verified.

Two more options:
- **gpt-oss-20b:** Apache-2.0, 21B total / 3.6B active, "within 16GB of memory", 53.2% SWE-bench Verified.
- **Devstral Small 2 24B (dense):** Apache-2.0, 256K context, 68.0% SWE-bench Verified and 22.5% Terminal Bench 2. It suits machines with 16–24 GB VRAM.

On 4 GB VRAM + 16 GB RAM, only Q3-class 30B-A3B models or gpt-oss-20b are realistic. Expect up to roughly 20 tok/s decode and slow prefill.

### Cited Findings
- **Qwen3.6-35B-A3B (Apr 2026)** [Primary for specs; vendor claim for scores] — [Qwen3.6-35B-A3B card](https://huggingface.co/Qwen/Qwen3.6-35B-A3B)
  - License apache-2.0. 35B total / 3B active parameters.
  - 40-layer hybrid of Gated DeltaNet and Gated Attention. 256 experts, with 8 routed + 1 shared active per token.
  - Context 262,144 natively, up to 1,010,000 with YaRN. Accepts image and video input.
  - Tool parser `qwen3_coder` for SGLang and vLLM.
  - SWE-bench used an internal scaffold with bash and file-edit tools at 200K context. Terminal-Bench used Harbor/Terminus-2, averaged over 5 runs.

  | Benchmark | Qwen3.5-27B | Gemma4-31B | Qwen3.5-35B-A3B | Gemma4-26B-A4B | **Qwen3.6-35B-A3B** |
  |---|---|---|---|---|---|
  | SWE-bench Verified | 75.0 | 52.0 | 70.0 | 17.4 | **73.4** |
  | SWE-bench Multilingual | 69.3 | 51.7 | 60.3 | 17.3 | **67.2** |
  | SWE-bench Pro | 51.2 | 35.7 | 44.6 | 13.8 | **49.5** |
  | Terminal-Bench 2.0 | 41.6 | 42.9 | 40.5 | 34.2 | **51.5** |
  | LiveCodeBench v6 | 80.7 | 80.0 | 74.6 | 77.1 | **80.4** |
  | MCPMark | 36.3 | 18.1 | 27.0 | 14.2 | **37.0** |
  | TAU3-Bench | 68.4 | 67.5 | 68.9 | 59.0 | **67.2** |

- GGUF availability: unsloth/Qwen3.6-35B-A3B-GGUF lists UD-IQ1_M, UD-IQ2_XXS, UD-IQ2_M, UD-IQ3_XXS, UD-IQ3_S, UD-Q2_K_XL, UD-Q3_K_M, IQ4_XS/NL, Q8_0, MXFP4_MOE, BF16 and more. UD-Q4_K_M is 22,134,528,992 bytes. [Primary] — [HF API](https://huggingface.co/api/models/unsloth/Qwen3.6-35B-A3B-GGUF?expand[]=gguf&expand[]=siblings&expand[]=usedStorage), [InsiderLLM](https://insiderllm.com/guides/qwen3-6-35b-a3b-gtx-1650-4gb-vs-rtx-3060/)
- **Qwen4-35B-A3B (Dec 2026):**
  - Specs: Apache-2.0, 35B total / 3B active, vision, 1M context. It had no scores in this guide's tables at its 2026-12-04 update. [3rd-party] — [Digital Applied](https://www.digitalapplied.com/blog/best-open-weight-coding-models-self-host-hardware-match-2026)
  - News coverage of the launch card [Search-summary; the official card was not read and MarkTechPost returned 403] — [MarkTechPost 2026-12-04](https://www.marktechpost.com/2026/12/04/alibaba-qwen4-35b-a3b-open-weight-moe-1m-context/), [Let's Data Science](https://letsdatascience.com/news/alibaba-qwen-releases-open-weight-qwen4-35b-a3b-under-apache-dfa38350), [The New Stack](https://thenewstack.io/alibaba-qwen4-open-weights/):
    - DeepSWE v1.1: 61.8, versus 58.7 for Qwen3.8-Flash-Next and 42.2 for Qwen3.8-27B.
    - Terminal-Bench (reported as "4.1"): 21.2, versus 24.2 for Qwen3.8-Flash-Next. One report credits this score to Artificial Analysis.
    - The predecessor Qwen3.8-Flash-Next is under the "Qwen Community License 1.0", not Apache-2.0.
  - colibri support [Vendor claim] — [colibri](https://github.com/JustVugg/colibri), [releases](https://github.com/JustVugg/colibri/releases):
    - Added in v2.4.0 (6 Dec), with "XML tool calls".
    - RAM table: UD-Q4_K_XL needs 10 GB minimum / 28 GB recommended; IQ3_XXS needs 8 GB minimum / 18 GB recommended.
- **Qwen3-Coder-30B-A3B (2025)**
  - About 64% SWE-bench Verified ("approximate, variant unconfirmed"); about 15 GB of weights at Q4. [3rd-party] — [Digital Applied](https://www.digitalapplied.com/blog/best-open-weight-coding-models-self-host-hardware-match-2026)
  - An independent study (25 Oct 2026, a single author) delegated coding tasks to a quantized Qwen3-Coder 30B-A3B worker. [3rd-party] — [arXiv 2610.34241](https://arxiv.org/abs/2610.34241)
    - The worker passed 12/15 and 14/15, versus 15/15 when the frontier model coded directly.
    - "Models behind a nominally compatible endpoint still differed in tool-call formatting, turn control".
    - The studies "do not rank models or runtimes".
- **gpt-oss-20b (Aug 2025)** [Vendor claim] — [openai/gpt-oss-20b](https://huggingface.co/openai/gpt-oss-20b)
  - Apache-2.0. "21B parameters with 3.6B active parameters".
  - MXFP4-quantized MoE weights; "run within 16GB of memory".
  - Reasoning effort levels: low, medium, high.
  - Native function calling, browsing and Python.
  - Must be used "with the harmony format as it will not work correctly otherwise".
  - SWE-bench Verified 53.2 at medium reasoning.
  - Runs on llama.cpp, Ollama, LM Studio, vLLM and SGLang.
- **Devstral Small 2 24B Instruct 2512 (Dec 2025)** [Vendor claim] — [Devstral Small 2 card](https://huggingface.co/mistralai/Devstral-Small-2-24B-Instruct-2512)
  - Apache 2.0. 24B dense. 256K context. Vision.
  - Tool calling via vLLM `--tool-call-parser mistral`.
  - "light enough to run on a single RTX 4090 or a Mac with 32GB RAM".
  - SWE-bench Verified 68.0%, SWE-bench Multilingual 55.7%, Terminal Bench 2 22.5%.
  - Recommended scaffolds: Mistral Vibe, Cline, Kilo Code, Claude Code, OpenHands, SWE Agent.
- **Other models from a 3rd-party compilation** [3rd-party] — [Digital Applied (Jun 29, updated Dec 4, 2026)](https://www.digitalapplied.com/blog/best-open-weight-coding-models-self-host-hardware-match-2026)
  - Nemotron 3 Nano (30B / 3B active): 38.8% SWE-bench Verified with the OpenHands scaffold; 16 GB GPU tier.
  - Qwen3-Coder-Next (80B / 3B active, Apache-2.0): 70.6% SWE-bench Verified, but about 46 GB at Q4_K_M.
  - Devstral 2 (123B, modified MIT): 72.2% SWE-bench Verified.
  - The guide warns that single-source vendor scores are "provisional until third-party audits land".
- **Gemma 4** comes in a 31B dense and a 26B-A4B MoE version. Qwen's own comparison scores Gemma4-26B-A4B at 17.4 SWE-bench Verified and 34.2 Terminal-Bench 2.0. These are competitor-run numbers, not Google-reported. [Vendor claim] — [Qwen3.6 card](https://huggingface.co/Qwen/Qwen3.6-35B-A3B)
- Gemma 4's KV cache is notably sensitive to quantization (KL 0.108–0.377 already at q8_0). [3rd-party measured] — [localbench](https://localbench.substack.com/p/kv-cache-quantization-benchmark)

### Inferences
Tiering for a beginner platform (all license picks below are Apache-2.0):

| Hardware tier | Suggested setup | Expected speed / notes |
|---|---|---|
| 4 GB VRAM + 16 GB RAM (target) | **Default:** gpt-oss-20b (MXFP4, experts on CPU). **Alternative:** Qwen3-Coder-30B-A3B at UD-Q3_K_XL / IQ3 with all experts on CPU. Context 16–32K, q8_0 KV cache. | Roughly 5–20 tok/s decode if the model is fully resident in RAM; slow prefill; agent turns with large prompts feel sluggish. |
| 8 GB VRAM + 32 GB RAM | Qwen3.6-35B-A3B or Qwen4-35B-A3B at Q4 with `--n-cpu-moe` | colibri reports 30 tok/s for Qwen3.6-35B-A3B on an RTX 3070 8 GB; llama.cpp on an RTX 3060 12 GB reaches 38–56 tok/s. |
| 16–24 GB VRAM | Devstral Small 2 24B at Q4, or a 30–35B-A3B model at Q4 fully on GPU (24 GB) | About 100+ tok/s on a 24 GB card per colibri's machine D. |

- License hygiene: Qwen3.8-Flash-Next is under the Qwen Community License and Nemotron under the NVIDIA Open Model License. Gemma's license was not verified. The image model Qwen-Image-2.1 is non-commercial.
- Tool-call formats differ by family: Qwen uses XML-style `qwen3_coder`, gpt-oss uses harmony, and Devstral uses the `mistral` parser. The platform must rely on runtime-side parsers (llama.cpp `--jinja`, which is on by default) and run per-model tool-call smoke tests. arXiv 2610.34241 shows formatting and turn-control issues are a major failure source.
- SWE-bench Verified figures are vendor-reported and scaffold-dependent. Terminal-Bench 2.0 and SWE-bench Pro were increasingly reported in 2026 model cards.

### Gaps
- No BFCL (function-calling) scores for these small models were found in the sources read.
- The official Qwen4-35B-A3B model card was not read. No SWE-bench Verified score was found, and its quantized sizes are unknown.
- Gemma 4's license, context length and Google-reported coding scores were not verified. GLM-4.7-Flash and GLM-4.x-Air details were not verified.
- Small dense models (≤9B) that fit entirely in 4 GB VRAM were not researched. This is a fallback tier worth covering.
- gpt-oss-20b's context length is not on the fetched card. It is commonly cited as 128K but was not verified here.

## Q5. Reliable hardware detection on Windows (and other platforms), and libraries

### Takeaway
Do not use WMI `Win32_VideoController.AdapterRAM` for VRAM: it is a uint32 that saturates just below 4 GiB, and 8–11 GB cards report 4,293,918,720 bytes. Use these sources instead:
- **DXGI** (`EnumAdapters1` → `DXGI_ADAPTER_DESC1`, plus `IDXGIAdapter3::QueryVideoMemoryInfo` for the live budget) to enumerate adapters from every vendor.
- **NVML** on NVIDIA for device-wide free and used memory.
- **The inference runtime's own device listing** (llama.cpp `--list-devices`, colibri `coli doctor`) as the final word.

In Rust, nvml-wrapper, hypomnesis and gpu-probe cover NVIDIA and DXGI. AMD iGPU memory reporting is unreliable.

### Cited Findings
- `Win32_VideoController.AdapterRAM` is typed uint32. [Primary] — [Microsoft Learn: Win32_VideoController](https://learn.microsoft.com/windows/win32/cimwin32prov/win32-videocontroller)
- Users report the same value, 4293918720, for 8 GB and 11 GB cards; reading the property as 64-bit does not help. [Anecdote] — [NVIDIA developer forum](https://forums.developer.nvidia.com/t/how-to-query-adapter-ram-for-cards-with-more-than-4-gb-c/69955), [Stack Overflow mirror](https://kiwix.lema.org/stackoverflow.com_en_all_2023-11/questions/68274009/wmi-win32-videocontroller-ram-4gb-limit)
- Microsoft also documents msinfo32 and DxDiag reporting unexpected adapter memory. [Search-summary] — [MS troubleshoot: msinfo32](https://learn.microsoft.com/en-us/troubleshoot/windows-client/setup-upgrade-and-drivers/msinfo32-report-wrong-display-adapter-ram), [KB2026022](https://support.microsoft.com/en-us/kb/2026022)
- WDDM accounting: TotalVideoMemory = DedicatedVideoMemory + DedicatedSystemMemory + SharedSystemMemory. [Primary-ish] — [Microsoft: Calculating Graphics Memory](https://msdn.microsoft.com/en-us/Library/Windows/Hardware/ff538322)
- Microsoft Q&A suggests reading the display adapter's registry keys instead of WMI. [Search-summary] — [MS Q&A](https://learn.microsoft.com/en-us/answers/a/1989467)
- **hypomnesis** (Rust crate, 0.2.x) [Primary-ish, crate docs/source] — [hypomnesis docs.rs](https://docs.rs/crate/hypomnesis/0.2.2), [dxgi.rs](https://docs.rs/crate/hypomnesis/0.2.1/source/src/gpu/dxgi.rs):
  - Uses NVML for device-wide memory and DXGI for per-process memory on Windows.
  - Its DXGI backend "Walks IDXGIFactory1::EnumAdapters1, filters NVIDIA adapters by PCI vendor ID, casts to IDXGIAdapter3, and calls QueryVideoMemoryInfo(DXGI_MEMORY_SEGMENT_GROUP_LOCAL)".
  - NVML's per-process query returns NOT_AVAILABLE under Windows.
  - Under WDDM, a process can commit GPU allocations that exceed physical VRAM.
  - NVML is loaded dynamically (nvml.dll / libnvidia-ml.so.1).
- **gpu-probe** (Rust crate, 0.1.0) uses NVML via nvml-wrapper, Linux DRM sysfs for AMD and Intel, and macOS system_profiler/sysctl. NVML is initialized once and intentionally never shut down. [Search-summary] — [gpu-probe README](https://docs.rs/crate/gpu-probe/0.1.0/source/README.md)
- AMD iGPU caveat from colibri's Windows doc: HIP-reported memory "did not track the firmware shared-memory setting", so colibri treats such devices as identity-only, with no automatic VRAM budget. [Primary] — [colibri docs/windows.md](https://github.com/JustVugg/colibri/blob/main/docs/windows.md)
- Data-center cards in TCC or MCDM mode expose no Vulkan device on Windows. [Primary] — [colibri docs/windows.md](https://github.com/JustVugg/colibri/blob/main/docs/windows.md)
- Vulkan as a cross-vendor path:
  - colibri runs on "any GPU with a Vulkan 1.2 driver" — [colibri](https://github.com/JustVugg/colibri).
  - llama.cpp provides `--list-devices` and `-dev/--device` to choose offload devices — [llama.cpp server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md).
- Apple Silicon unified memory is modeled as a distinct memory type in HF's hardware schema, and llmfit detects unified memory. [Primary] — [HF docs: Hardware](https://huggingface.co/docs/hub/hardware), [llmfit README](https://raw.githubusercontent.com/AlexsJones/llmfit/HEAD/README.md)

### Inferences
- Proposed Windows detection pipeline (consent-gated):
  1. **DXGI adapter enumeration:** vendor ID, 64-bit DedicatedVideoMemory, and live budget via QueryVideoMemoryInfo. Skip the Microsoft Basic Render Driver.
  2. **NVML (NVIDIA only):** free and used VRAM, driver version and compute capability (an RTX 3050 Laptop is sm_86), to choose between CUDA and Vulkan builds and to check colibri's "compute capability 8.0 and newer" requirement.
  3. **RAM and disk:** total and available RAM via GlobalMemoryStatusEx or the `sysinfo` crate, plus free space on the model drive.
  4. **Runtime confirmation:** run `llama-server --list-devices` / `llama-fit-params` to confirm what the engine actually sees.
  5. **Short benchmark:** a quick llama-bench run.
- Laptops share VRAM with the desktop on some Optimus/MUX configurations, so reserve a margin. Raising `--fit-target` above the 1024 MiB default does this.
- The Rust stack can be `windows`-rs for DXGI (all vendors), `nvml-wrapper` for NVIDIA, and `sysinfo` for CPU, RAM and disks. wgpu adapter info is not a reliable VRAM source (unverified, see Gaps).

### Gaps
- The registry value `HardwareInformation.qwMemorySize` (64-bit VRAM in the display adapter class key) was not confirmed by any source found.
- The `sysinfo` crate's GPU capabilities, wgpu's memory reporting, and Vulkan `VK_EXT_memory_budget` behavior were not verified in this session.
- NVIDIA's Windows "CUDA – Sysmem Fallback Policy" was not verified. Under it, CUDA allocations can silently spill into shared system memory and drastically slow llama.cpp; this matters for 4 GB cards and should be researched separately.
- Intel Arc and AMD discrete GPU detection specifics on Windows (ADLX, Level Zero) were not researched.
- Search-result titles say ggml (llama.cpp's organization) joined Hugging Face. This was not verified, and it is relevant to llama.cpp's stewardship and long-term maintenance.
