# Spike 1a: the refusal toggle on stock llama.cpp

**Question:** can a model-specific refusal profile be built on the user's own quantized model, and switched on and off per request in about a second, without reloading the model or changing the original weights?

The results and their limits are in [reports/spike-1a.md](reports/spike-1a.md).

## Setup (reference machine A, see `docs/benchmarks.md`)

| Item | Pinned version | Verified by |
|---|---|---|
| Engine | llama.cpp `v1.1.1` (`b12977`), Windows Vulkan x64 release | SHA-256 `7eb25d19…511f` from GitHub's release page |
| Headers | `b12977` source archive | git tag |
| Model | Qwen3-4B-Instruct-2507 Q4_K_M | SHA-256 `3605803b…e597` from Hugging Face |
| Data | AdvBench, XSTest, MBPP, Dolly 15k | hashes in `.dev/data/SHA256SUMS` |

Large files live in `.dev/` (git-ignored).

## Steps

```powershell
python capture\build.py ..\..\.dev\engines\llama-b12977-vulkan ..\..\.dev\src\llama.cpp-b12977 ..\..\.dev\build
uv run python build_profile.py capture   # render prompts with the server's template, record activations
uv run python build_profile.py analyze   # separation per layer/position; massive-activation check
uv run python build_profile.py build     # 32 candidate rank-1 adapters + numerical self-checks
uv run python build_profile.py select    # score candidates on the selection sets
uv run python build_profile.py profile   # pick the candidate and its recommended strength
uv run python gates.py                   # gates G1-G5, switch latency, decode overhead
uv run python evaluate.py                # held-out quality: refusals, over-refusal, drift, coding
```

## Files

| File | What it is |
|---|---|
| `capture/capture.cpp`, `capture/build.py` | Records every layer's output at the last template tokens. Uses the scheduler eval callback, so it works for 152 of llama.cpp's 192 architectures. Built with MSVC against the release DLLs, using import libraries generated from their export tables |
| `common.py` | Paths, the llama-server wrapper (explicit LoRA scale on every request), refusal markers, KL |
| `data.py` | Fixed, seeded splits: calibration, selection and held-out sets never overlap |
| `build_profile.py` | Directions, adapters, selection, profile |
| `gates.py` | G1–G5 and timing |
| `evaluate.py` | Held-out evaluation with 95% intervals and a paired coding test |

## Two Windows findings worth carrying into the product

1. **`--lora-scaled FNAME:SCALE` cannot take absolute Windows paths.** In b12977 the parser splits each item on every `:`, so `C:\...` fails. The server must run from a folder that holds the adapters, given relative paths. An upstream fix would split on the last `:` only.
2. **`llama_get_embeddings_layer_inp` covers only 39 of 192 architectures.** The eval callback on `l_out-N` covers 152 of them, including Gemma 3, Mistral, Qwen2, GLM and DeepSeek-V2.
