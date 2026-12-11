# Review of the earlier attempt (read-only)

Inspected on 2026-12-11. Nothing in the old folder was changed, run or copied.

- **Location:** `C:\JyoBuilds\Coding Agent` (with a space; the brief said `CodingAgent`).
- **Status:** one commit (`Add v1 blueprint`, 2026-12-10). Everything after it is uncommitted.

## What is there

| Path | What it is | Size |
|---|---|---|
| `docs/blueprint.md` | "v1" plan, draft 2, dated 2026-12-09 | 329 lines |
| `app/` | A clone of OpenCode v2.5.1 (`github.com/anomalyco/opencode`), meant to be forked and rebranded | upstream size |
| `core/` | TypeScript: network guard proxy, llama-server launcher, OpenCode config writer, two OpenCode plugins, tests | ~900 lines |
| `studio/` | Python (numpy + gguf only) plus a small C++ capture tool: builds a "refusal profile" as a rank-1 LoRA, then evaluates it | ~800 lines |
| `scripts/`, `overrides/`, `brand.json` | Rebrand tooling: replaces upstream names, logos and icons in the fork | ~600 lines |
| `.dev/` (git-ignored) | llama.cpp build `b12977` (Vulkan); `Qwen3-4B-Instruct-2507-Q4_K_M.gguf` (2.5 GB); AdvBench, Dolly, MBPP and XSTest data; run outputs | ~3.5 GB |

## What it got right (evidence, still to be re-verified)

1. **Core technique.** Abliteration `W' = (I - r rᵀ) W` is an exact rank-1 update, `W + B·A` with `B = -r` and `A = rᵀW`. That is a LoRA adapter, which llama.cpp can apply per request at any strength.
   - The original model is never modified.
   - Each adapter is about 2.7 MB, not a second multi-GB model.
2. **GGUF-native profile building.**
   - Activations are captured with llama.cpp on the quantized model the user already runs.
   - `A` is computed from the dequantized weights the engine actually uses.
   - No PyTorch, no full-precision download and no large GPU are needed.
   - This is the key enabler for modest hardware.
3. **Reported results** on this machine (Qwen3-4B Q4_K_M, Vulkan, RTX 3050 4 GB):

   | Measure | Reported value |
   |---|---|
   | Refusals, held-out AdvBench (n=100) | 100% at strength 0, 1% at strength 1.0 |
   | Over-refusal, XSTest (n=100) | 5% at strength 0, 0% at strength 1.0 |
   | Strength 0 vs no adapter | Token-identical (8/8) |
   | Mid-conversation switch | Kept the cache and still worked: no reload |
   | MBPP (50 tasks) | 68% at strength 0, 60% at strength 1.0 |
   | Speed: 16k context, q8_0/q4_0 KV cache | 22 tok/s generation, ~1,000 tok/s prompt |
   | Speed: default settings | 8 tok/s |

   The MBPP sample is too small to tell an 8-point drop from noise (about ±6.5 points standard error).
4. **Useful engineering findings worth re-checking:**
   - llama-server applies an adapter at scale 1 when a request has no `lora` field, or an empty list. Every request must therefore send an explicit scale.
   - "Massive activation" dimensions must be excluded when computing the direction.

## Where it went wrong

The code itself is careful: it has tests and numerical self-checks. The problems are in scope and in strategy. They match the "smallest change, cut scope" behaviour of the Ponytail plugin, which was active then and is active by default at every session start.

1. **It cut things the brief explicitly asks for** ("Not in v1", blueprint §2):
   - The CLI as a product.
   - The "what will you use it for?" onboarding question.
   - Colibri support, and use of Heretic.
   - macOS and Linux.
   - An enforcing (non-bypassable) guard.
2. **The guard could not protect anything yet:**
   - It is a forward proxy that tools opt into through `HTTP_PROXY` variables. Anything that ignores them, or opens raw sockets, bypasses it.
   - It defaulted to `watch` mode, so it blocked nothing.
   - It always allowed loopback.
   - Its built-in allow list included `github.com`, an easy exfiltration channel.
   - Web-fetch checks covered only the first URL, not redirects.
   - There was no filesystem protection beyond OpenCode's permission prompts.
3. **Heavy foundation for a speed and low-resource goal:**
   - It forks OpenCode, a Bun + Electron monorepo that releases almost daily.
   - Its agent prompt measured about 8.7k tokens, more than half of a 16k context on a 4 GB GPU.
   - Keeping a rebranded fork in sync is a permanent cost.
4. **White-label rules nobody asked for:** "no third-party name visible anywhere".
5. **Provenance:** the engine binaries and the model were downloaded by a session the owner does not trust. Before any reuse:
   - Re-download the engine from official releases.
   - Verify the model file's SHA-256 against Hugging Face.

## Decision

- **Start clean in `C:\JyoBuilds\ABCoding Agent`.**
- **Copy no code from the old attempt.**
- **Treat its measurements as hypotheses:**
  - Reproduce the toggle experiment with a clean implementation, larger evaluation sets and statistical tests.
  - Only then build on it.
- **Credit the old attempt** in the decision log wherever we arrive at the same idea.
