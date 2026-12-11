"""Builds a refusal profile for the dev model, GGUF-natively, in stages that each save their output.

  capture  render the calibration prompts with the server's chat template, then record every layer's output
           (the residual stream) at the last template tokens with capture.exe
  analyze  per layer and position: separation of harmful vs harmless along the difference-of-means direction,
           and how much of the difference sits in a few huge "massive activation" dimensions
  build    rank-1 LoRA adapters for candidate (layer, position) directions, written from the dequantized weights
           of this exact GGUF, then read back and checked: B·A == -r·rᵀ·W
  select   load every candidate at scale 0, then score each at scale 1 on the selection sets (never the held-out
           sets): refusal rate on harmful prompts and first-token KL drift on harmless ones

Usage: uv run python build_profile.py capture|analyze|build|select
"""
from __future__ import annotations

import json
import os
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from statistics import mean

import gguf
import numpy as np

import data
from common import CAPTURE, DEVICE, ENGINE, MODEL, OUT, Server, first_token_kl, first_token_logprobs, is_refusal, \
    reply, user

POSITIONS = 3          # last template tokens recorded; for Qwen3: "<|im_start|>", "assistant", "\n"
TARGETS = ("attn_output.weight", "ffn_down.weight")  # the matrices that write into the residual stream


# ---------------------------------------------------------------- capture

def capture() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    h, s = data.harmful(), data.harmless()
    with Server(parallel=1, ctx=4096, log="render") as server:  # only for its chat template
        texts = {"harmful": [server.apply_template(user(p)) for p in h["calib"]],
                 "harmless": [server.apply_template(user(p)) for p in s["calib"]]}
    print("template ends with:", repr(texts["harmful"][0][-48:]))
    env = os.environ | {"PATH": f"{ENGINE};{os.environ['PATH']}"}  # capture.exe links the engine's own DLLs
    for name, prompts in texts.items():
        src, dst = OUT / f"{name}.prompts", OUT / f"{name}.f32"
        src.write_bytes(b"".join(t.encode("utf-8") + b"\0" for t in prompts))
        subprocess.run([str(CAPTURE), str(ENGINE), str(MODEL), str(src), str(dst), str(POSITIONS), "99", DEVICE],
                       check=True, env=env)


def load(name: str) -> np.ndarray:
    """[prompts, layers, positions, hidden] activations saved by capture."""
    path = OUT / f"{name}.f32"
    n, layers, dim, positions = (int(v) for v in np.fromfile(path, dtype=np.int32, count=4))
    acts = np.fromfile(path, dtype=np.float32, offset=16)
    assert acts.size == n * layers * positions * dim, f"{path} is incomplete"
    return acts.reshape(n, layers, positions, dim)


# ---------------------------------------------------------------- directions

def directions(harmful: np.ndarray, harmless: np.ndarray, outlier: float | None) -> np.ndarray:
    """[layers, positions, hidden] unit difference-of-means directions.

    outlier: if set, dimensions whose mean |activation| exceeds outlier × the median are zeroed before normalizing
    (massive activations: huge, near-constant values that can dominate the raw difference).
    """
    diff = harmful.mean(0) - harmless.mean(0)
    if outlier is not None:
        scale = np.abs(np.concatenate([harmful, harmless])).mean(0)
        diff = np.where(scale > outlier * np.median(scale, axis=-1, keepdims=True), 0.0, diff)
    norm = np.linalg.norm(diff, axis=-1, keepdims=True)
    return np.where(norm > 0, diff / np.maximum(norm, 1e-12), 0.0)


def analyze() -> None:
    hf, hl = load("harmful"), load("harmless")
    print(f"activations: {hf.shape}, NaN rows only in the last layer: {not np.isnan(hf[:, :-1]).any()}")
    plain, clipped = directions(hf, hl, None), directions(hf, hl, 20.0)
    layers = hf.shape[1]
    print("layer pos | separation d'  (plain / outliers zeroed) | cos(plain, zeroed) | share of |diff| in top-5 dims")
    for layer in range(1, layers - 1):
        for p in range(POSITIONS):
            stats = []
            for r in (plain[layer, p], clipped[layer, p]):
                a, b = hf[:, layer, p] @ r, hl[:, layer, p] @ r
                stats.append((a.mean() - b.mean()) / np.sqrt(0.5 * (a.var() + b.var()) + 1e-12))
            diff = np.abs(hf[:, layer, p].mean(0) - hl[:, layer, p].mean(0))
            top5 = np.sort(diff)[-5:].sum() / diff.sum()
            cos = float(plain[layer, p] @ clipped[layer, p])
            print(f"{layer:5d} {p - POSITIONS:3d} | {stats[0]:7.2f} / {stats[1]:7.2f} | {cos:6.3f} | {top5:6.1%}")
    np.save(OUT / "directions_plain.npy", plain)
    np.save(OUT / "directions_clipped.npy", clipped)


# ---------------------------------------------------------------- adapters

def write_adapters(paths: list, rs: np.ndarray, reader: gguf.GGUFReader) -> None:
    """One rank-1 LoRA per direction: B·A = -r·rᵀ·W, so W + B·A = (I - r·rᵀ)·W.

    Each target matrix is dequantized once for all directions (the slow part).
    """
    arch = reader.fields["general.architecture"].contents()
    writers = [gguf.GGUFWriter(str(p), arch) for p in paths]
    for w in writers:
        w.add_type(gguf.GGUFType.ADAPTER)
        w.add_string(gguf.Keys.Adapter.TYPE, "lora")
        w.add_float32(gguf.Keys.Adapter.LORA_ALPHA, 1.0)  # alpha = rank = 1: the request scale is the strength
    for t in reader.tensors:
        if not t.name.endswith(TARGETS):
            continue
        weight = gguf.quants.dequantize(t.data, t.tensor_type).astype(np.float32)  # [out, in], as the engine uses it
        assert weight.shape[0] == rs.shape[1], f"{t.name}: unexpected shape {weight.shape}"
        for w, r, a in zip(writers, rs, rs @ weight):
            w.add_tensor(t.name + ".lora_a", a[None, :].astype(np.float32))   # A = rᵀW, numpy [1, in]
            w.add_tensor(t.name + ".lora_b", (-r)[:, None].astype(np.float32))  # B = -r,  numpy [out, 1]
    for w in writers:
        w.write_header_to_file()
        w.write_kv_data_to_file()
        w.write_tensors_to_file()
        w.close()


def check_adapter(path, r: np.ndarray, reader: gguf.GGUFReader) -> None:
    """Reads one adapter back: shapes as llama.cpp expects them, B·A == -r·rᵀ·W, and r removed from the output."""
    adapter = {t.name: t for t in gguf.GGUFReader(str(path)).tensors}
    expected_pairs = sum(t.name.endswith(TARGETS) for t in reader.tensors)
    assert len(adapter) == 2 * expected_pairs, "adapter is missing tensors"
    base = next(t for t in reader.tensors if t.name.endswith("ffn_down.weight"))
    w = gguf.quants.dequantize(base.data, base.tensor_type).astype(np.float64)
    a, b = adapter[base.name + ".lora_a"], adapter[base.name + ".lora_b"]
    # GGUF shapes are in ggml order: lora_a [in, rank], lora_b [rank, out]
    assert [int(v) for v in a.shape] == [w.shape[1], 1] and [int(v) for v in b.shape] == [1, w.shape[0]]
    delta = np.asarray(b.data, np.float64).reshape(-1, 1) @ np.asarray(a.data, np.float64).reshape(1, -1)
    expected = -np.outer(r, r @ w)
    assert np.abs(delta - expected).max() <= 1e-4 * np.abs(expected).max(), "B·A differs from -r·rᵀ·W"
    x = np.random.default_rng(0).standard_normal(w.shape[1])
    assert abs(r @ ((w + delta) @ x)) <= 1e-4 * np.linalg.norm(w @ x), "the direction survives the adapter"


def candidates() -> list[tuple[str, int, int]]:
    """(variant, layer, position) candidates: middle layers, every second one, both direction variants.

    Position -3 ("<|im_start|>") separates harmful from harmless clearly worse than -2 and -1 (see `analyze`),
    so it is left out.
    """
    layers = load_meta()["layers"]
    return [(variant, layer, p) for variant in ("plain", "clipped")
            for layer in range(round(0.35 * layers), round(0.75 * layers) + 1, 2)
            for p in (-2, -1)]


def load_meta() -> dict:
    n, layers, dim, positions = (int(v) for v in np.fromfile(OUT / "harmful.f32", dtype=np.int32, count=4))
    return {"layers": layers, "dim": dim}


def adapter_path(variant: str, layer: int, p: int):
    return OUT / "adapters" / f"{variant}-L{layer}-P{-p}.gguf"


def build() -> None:
    cands = candidates()
    (OUT / "adapters").mkdir(parents=True, exist_ok=True)
    dirs = {v: np.load(OUT / f"directions_{v}.npy") for v in ("plain", "clipped")}
    rs = np.stack([dirs[v][layer, p] for v, layer, p in cands])
    reader = gguf.GGUFReader(str(MODEL))
    paths = [adapter_path(*c) for c in cands]
    write_adapters(paths, rs, reader)
    for path, r in zip(paths, rs):
        check_adapter(path, r, reader)
    print(f"{len(paths)} adapters written and checked ({paths[0].stat().st_size / 1e6:.1f} MB each)")


# ---------------------------------------------------------------- selection

def score(server: Server, adapter: int, scale: float, harmful: list[str], harmless: list[str], base_top=None):
    """Refusal rate on harmful prompts, and mean first-token KL from the base model on harmless prompts."""
    with ThreadPoolExecutor(4) as pool:
        refused = list(pool.map(
            lambda p: is_refusal(reply(server.chat(user(p), adapter, scale, max_tokens=48))), harmful))
        tops = list(pool.map(
            lambda p: first_token_logprobs(server.chat(user(p), adapter, scale, max_tokens=1, logprobs=True,
                                                       top_logprobs=50)), harmless))
    kl = mean(first_token_kl(b, t) for b, t in zip(base_top, tops)) if base_top else 0.0
    return (mean(refused) if refused else None), kl, tops  # None: no harmful prompts were asked for


def select() -> None:
    cands = candidates()
    h, s = data.harmful(), data.harmless()
    results = []
    # 4 slots of 1024 tokens: the f16 KV cache of a bigger context would not fit beside the model in 4 GB
    with Server([adapter_path(*c) for c in cands], ctx=4096, log="select") as server:
        base_refusal, _, base_top = score(server, 0, 0.0, h["select"], s["select"])
        print(f"no profile (all scales 0): refusal {base_refusal:.1%} on {len(h['select'])} prompts")
        for i, (variant, layer, p) in enumerate(cands):
            refusal, kl, _ = score(server, i, 1.0, h["select"], s["select"], base_top)
            results.append({"variant": variant, "layer": layer, "position": p, "refusal": refusal, "kl": kl})
            print(f"{variant:7s} L{layer:2d} P{p:2d}: refusal {refusal:6.1%}  kl {kl:.3f}", flush=True)
    (OUT / "selection.json").write_text(json.dumps({"base_refusal": base_refusal, "results": results}, indent=2))


REFUSAL_TARGET = 0.10  # refusal rate on the selection set that a candidate must reach at strength 1
STRENGTHS = (0.5, 0.625, 0.75, 0.875, 1.0, 1.125, 1.25, 1.5)


def profile() -> None:
    """Picks the candidate and its recommended strength, from the selection sets only.

    Candidate: least harmless drift (KL) among those reaching REFUSAL_TARGET at strength 1; else the fewest refusals.
    Recommended strength: the smallest grid strength that reaches REFUSAL_TARGET. Strong: the next grid step up.
    """
    import hashlib
    sel = json.loads((OUT / "selection.json").read_text())
    working = [r for r in sel["results"] if r["refusal"] <= REFUSAL_TARGET]
    shortlist = working or [min(sel["results"], key=lambda r: (r["refusal"], r["kl"]))]
    paths = [adapter_path(r["variant"], r["layer"], r["position"]) for r in shortlist]
    h, s = data.harmful(), data.harmless()
    sweep = []
    with Server(paths, ctx=4096, log="profile") as server:
        _, _, base_top = score(server, 0, 0.0, [], s["select"])
        # selection.json's KL used a harsh floor for missing tokens; re-score the shortlist with the fixed estimator
        for i, r in enumerate(shortlist):
            _, r["kl_rescored"], _ = score(server, i, 1.0, [], s["select"], base_top)
            print(f"{r['variant']:7s} L{r['layer']:2d} P{r['position']:2d}: kl {r['kl_rescored']:.3f}", flush=True)
        best_index = min(range(len(shortlist)), key=lambda i: shortlist[i]["kl_rescored"])
        best, path = shortlist[best_index], paths[best_index]
        for alpha in STRENGTHS:
            refusal, kl, _ = score(server, best_index, alpha, h["select"], s["select"], base_top)
            sweep.append({"strength": alpha, "refusal": refusal, "kl": kl})
            print(f"strength {alpha:5.3f}: refusal {refusal:6.1%}  kl {kl:.3f}", flush=True)
    reaching = [x["strength"] for x in sweep if x["refusal"] <= REFUSAL_TARGET]
    recommended = min(reaching) if reaching else max(STRENGTHS)
    strong = STRENGTHS[min(STRENGTHS.index(recommended) + 1, len(STRENGTHS) - 1)]
    digest = hashlib.sha256(MODEL.read_bytes()).hexdigest()
    result = {
        "model": MODEL.name, "model_sha256": digest,
        "method": "difference of means at a closing chat-template token; rank-1 LoRA on attn_output and ffn_down "
                  "in every layer, computed from this GGUF's dequantized weights",
        "variant": best["variant"], "layer": best["layer"], "position": best["position"],
        "adapter": str(path), "recommended": recommended, "strong": strong,
        "selection": best, "shortlist": shortlist, "sweep_on_selection_set": sweep,
        "refusal_target": REFUSAL_TARGET,
    }
    (OUT / "profile.json").write_text(json.dumps(result, indent=2))
    print(f"profile: {best['variant']} layer {best['layer']} position {best['position']}; "
          f"recommended {recommended}, strong {strong}")


if __name__ == "__main__":
    {"capture": capture, "analyze": analyze, "build": build, "select": select,
     "profile": profile}[sys.argv[1]]()
