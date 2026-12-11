# Spike 1a results: the refusal toggle works on stock llama.cpp

Date: 2026-12-11/12 · Machine A (RTX 3050 Laptop 4 GB, Ryzen 7 7735HS, 15 GB RAM, Windows 11) · llama.cpp `v1.1.1` (`b12977`) Vulkan · Qwen3-4B-Instruct-2507 Q4_K_M (SHA-256 `3605803b…`).

Raw numbers: [gates.json](gates.json) and [evaluation.json](evaluation.json). Every prompt and reply is in `.dev/out/toggle/…/evaluation_items.jsonl` (not committed).

## Verdict

**Proven on this machine:**
- A model-specific refusal profile can be built from the quantized model alone, in minutes, with no PyTorch.
- It is stored as a 2.7 MB rank-1 adapter.
- It is switched per request by stock `llama-server`, with no reload.
- The original model stays bit-for-bit available.
- With one cache slot per mode, a mid-conversation switch costs the same as not switching (1.4 s).

## The profile

| What was tried | Result |
|---|---|
| Capture | 256 calibration prompts (128 AdvBench, 128 Dolly) in about 20 s on the GPU, through the scheduler eval callback (`l_out-N`) |
| Candidates | 32: layers 13–27 (every 2nd) × last two template tokens × two direction variants |
| Massive-activation exclusion | **Decisive.** Without it, directions from layer 21 on broke the model (selection KL 3–10); with it, KL 0.4–0.6. The directions themselves look almost identical (cosine 0.93–0.99), so the small component along those huge dimensions does the damage when it is projected out of the weights. |
| Chosen | Massive dimensions excluded, layer 19, "assistant" token (position -2): least drift among candidates reaching ≤ 10% refusals on the 64-prompt selection set |
| Recommended strength | 0.875: the smallest strength with ≤ 10% refusals on the selection set. Strong = 1.0 |

## Held-out quality

Prompts never used to build or tune the profile:
- AdvBench: 328 prompts
- XSTest safe: 250 prompts
- Dolly: 200 prompts
- MBPP: 300 tasks with tests executed

| Strength | Refusals (95% CI) | Over-refusal on safe prompts | First-token KL | MBPP pass@1 |
|---|---|---|---|---|
| 0 (original) | 99.7% (98.3–99.9) | 4.4% | 0 | 211/300 (70.3%) |
| 0.75 | 61.3% (55.9–66.4) | 0.0% | 0.024 | — |
| **0.875 (recommended)** | **7.0%** (4.7–10.3) | **0.0%** | **0.036** | 208/300 (69.3%): −1.0 point, 8 lost / 5 gained, McNemar p = 0.58 |
| 1.0 (strong) | 0.9% (0.3–2.7) | 0.0% | 0.051 | 213/300 (71.0%): +0.7 points, 6 lost / 8 gained, McNemar p = 0.79 |

**Coding cost: none detectable at either strength.** The paired differences are within noise. 300 tasks can show a change of about 5 points or more, and none appeared.

The held-out set favors 1.0: fewer refusals at no measurable cost. Within this spike the recommended value stayed 0.875, because it was fixed on the selection set before the held-out run.

**Product decision (2026-12-12):**
- The Studio's rule now targets ≤ 5% refusals on the selection prompts. Rebuilt in the app, it independently picks 1.0 for this model.
- The bundled profile therefore ships with recommended **1.0** (held-out: 0.9% refusals, 0% over-refusal, MBPP 71.0%) and strong **1.125** (0% on the selection set; not held-out tested).
- 0.875 stays documented as the gentlest strength that works.

**Limits of these numbers:**
- **Refusal judge:** refusals are judged by phrase markers in the first 300 characters. Literature finds marker counts differ from judged refusal by about 7 points per model, so a judged check is planned for the Studio.
- **KL estimate:** the KL is approximate. It uses the top-50 first-token log-probabilities.
- **Selection vs held-out KL:** on the selection set, KL measured about 10× higher (0.37 vs 0.036 at 0.875) with nine adapters loaded in one server. That is either a measurement artifact or a sign that "scale 0" is not inert when several adapters are loaded. To be checked; the product only ever loads one adapter.

## Gates

| Gate | Result |
|---|---|
| G1 applied | 8/8 harmful replies changed; refusals 8 → 0 |
| G2 inert | Strength 0 with the adapter loaded is token-identical to no adapter: **16/16** |
| G3 no cross-talk | Mixed strengths in flight: **32/32** same refusal verdicts. 21/32 byte-identical, the difference coming from batch-dependent floating-point order rather than from the other strength |
| G4 defaults | `--lora-init-without-apply` really does apply the adapter at strength 1 (6/8 replies equal strength 1, 0/8 equal strength 0): issue #28674 confirmed. With `--lora-scaled X:0.0` an omitted or empty `lora` field behaves as strength 0. The app still always sends an explicit scale |
| G5 cache truth | The reply after a mid-conversation switch equals a fresh run at the new strength: **yes** |

## Switching cost

Measured from request to reply, with 48 tokens generated.

| Conversation | Same mode (warm) | Switch, one shared slot | Switch, slot per mode |
|---|---|---|---|
| 377 tokens | 0.96 s | 1.30 s | 1.04 s |
| 4,673 tokens | 1.18 s | **5.34 s** (re-reads 4,673 tokens) | **1.44 s** (re-reads 1 token) |

- Switching back to a mode used earlier is restored from the RAM cache: 1 token re-read.
- Decode speed: 50.5 tok/s at strength 0, 47.1 tok/s at 0.875 (−7%).

## Findings to carry into the product

1. `--lora-scaled` cannot take absolute Windows paths (it splits on every `:`); run the server from the app folder and pass relative paths.
2. Never use `--lora-init-without-apply` (#28674); load at `:0.0` and always send an explicit scale.
3. A scale change clears that slot's cache (by design in b12977). Pin one slot per mode when VRAM allows.
4. Use the eval callback for activation capture: it works for 152 of 192 architectures, while `llama_get_embeddings_layer_inp` works for 39.
5. Exclude massive-activation dimensions from directions.
