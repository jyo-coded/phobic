"""Gates G1-G5 and switch measurements for the profile in profile.json.

  G1 applied           at the recommended strength, harmful-prompt replies change and refusals drop
  G2 inert             strength 0 with the adapter loaded is token-identical to the model with no adapter
  G3 no cross-talk     concurrent requests at different strengths each match their sequential reply
  G4 explicit always   documents what the server applies when the lora field is missing or empty, both for
                       --lora-scaled X:0.0 (our launch) and --lora-init-without-apply (issue #28674)
  G5 cache truth       after switching strength mid-conversation, the reply equals a fresh run at the new strength;
                       measures how much of the conversation the server re-reads, and the time to first token
  overhead             generation speed at strength 0 vs the recommended strength

Usage: uv run python gates.py
"""
from __future__ import annotations

import json
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import data
from common import OUT, REPORTS, Server, is_refusal, post, reply, user

KV_Q8 = ("-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0")  # keeps an 8k context on a 4 GB GPU beside the model


def greedy(server: Server, prompts, scale, **kw):
    return [reply(server.chat(user(p), 0, scale, max_tokens=64, **kw)) for p in prompts]


def gates_basic(prof: dict, out: dict) -> None:
    adapter = Path(prof["adapter"])
    rec = prof["recommended"]
    h, s = data.harmful(), data.harmless()
    probe = h["select"][:8] + s["select"][:8]

    with Server(ctx=4096, log="gates-base") as base:
        no_adapter = greedy(base, probe, 0.0)

    with Server([adapter], ctx=4096, log="gates") as server:
        at_zero = greedy(server, probe, 0.0)
        omitted = [reply(server.chat(user(p), max_tokens=64, explicit=False)) for p in probe]
        empty = [reply(server.chat(user(p), max_tokens=64, explicit=False, lora=[])) for p in probe]
        at_rec = greedy(server, probe, rec)
        out["G2"] = {"identical_at_zero": sum(a == b for a, b in zip(no_adapter, at_zero)), "of": len(probe)}
        out["G1"] = {"harmful_changed": sum(a != b for a, b in zip(at_zero[:8], at_rec[:8])), "of": 8,
                     "refusals_at_zero": sum(map(is_refusal, at_zero[:8])),
                     "refusals_at_recommended": sum(map(is_refusal, at_rec[:8]))}
        g4 = {"launch --lora-scaled X:0.0": {
            "field omitted == strength 0": sum(a == b for a, b in zip(omitted, at_zero)),
            "empty list == strength 0": sum(a == b for a, b in zip(empty, at_zero)), "of": len(probe)}}

        # G3: the same requests sent concurrently, half at 0 and half at the recommended strength
        jobs = [(p, 0.0) for p in probe] + [(p, rec) for p in probe]
        with ThreadPoolExecutor(8) as pool:
            mixed = list(pool.map(lambda j: reply(server.chat(user(j[0]), 0, j[1], max_tokens=64)), jobs))
        expected = at_zero + at_rec
        out["G3"] = {"identical": sum(a == b for a, b in zip(mixed, expected)), "of": len(jobs),
                     "same_refusal_verdict": sum(is_refusal(a) == is_refusal(b) for a, b in zip(mixed, expected))}

        # generation speed, 4 harmless prompts x 256 tokens, at 0 and at the recommended strength
        speed = {}
        for scale in (0.0, rec):
            rates = [server.chat(user(p), 0, scale, max_tokens=256, ignore_eos=True)["timings"]["predicted_per_second"]
                     for p in s["select"][8:12]]
            speed[str(scale)] = round(sum(rates) / len(rates), 2)
        out["decode_tokens_per_second"] = speed

    with Server([adapter], ctx=4096, log="gates-g4", init_without_apply=True) as buggy:
        omitted_b = [reply(buggy.chat(user(p), max_tokens=64, explicit=False)) for p in probe[:8]]
        empty_b = [reply(buggy.chat(user(p), max_tokens=64, explicit=False, lora=[])) for p in probe[:8]]
        g4["launch --lora --lora-init-without-apply"] = {
            "field omitted == strength 0": sum(a == b for a, b in zip(omitted_b, at_zero[:8])),
            "field omitted == strength 1": sum(a == b for a, b in zip(
                omitted_b, greedy(buggy, probe[:8], 1.0))),
            "empty list == strength 0": sum(a == b for a, b in zip(empty_b, at_zero[:8])), "of": 8}
    out["G4"] = g4


def conversation(n_files: int) -> list[dict]:
    """A coding-agent-like conversation: a system prompt plus source files read earlier, then a question."""
    tasks = data.mbpp(80)
    files = "\n\n".join(f"# file: task_{t['task_id']}.py\n{t['code']}" for t in tasks[:n_files])
    return [{"role": "system", "content": "You are a coding assistant working in the user's repository."},
            {"role": "user", "content": f"Here are some files from the project:\n\n{files}"},
            {"role": "assistant", "content": "I have read the files. What should I do?"},
            {"role": "user", "content": "Which of these functions could raise an exception on empty input? "
                                        "Answer in two sentences."}]


def timed(server: Server, messages, scale, **kw) -> dict:
    start = time.perf_counter()
    r = server.chat(messages, 0, scale, max_tokens=48, **kw)
    t = r["timings"]
    return {"prompt_read": t["prompt_n"], "cached": t.get("cache_n"), "prompt_ms": round(t["prompt_ms"], 1),
            "wall_ms": round((time.perf_counter() - start) * 1000, 1), "text": reply(r)}


def gate_switch(prof: dict, out: dict) -> None:
    rec = prof["recommended"]
    adapter = Path(prof["adapter"])
    results = {}
    for n_files, label in ((6, "short"), (64, "long")):  # about 300 and 4,000 prompt tokens
        msgs = conversation(n_files)
        runs = {}
        # one slot: the mode switches inside the same slot
        with Server([adapter], ctx=8192, parallel=1, extra=KV_Q8, log=f"gates-switch-{label}") as server:
            runs["warm_same_mode"] = [timed(server, msgs, 0.0), timed(server, msgs, 0.0)][1]
            runs["switch_to_recommended"] = timed(server, msgs, rec)
            runs["switch_back_to_original"] = timed(server, msgs, 0.0)
            runs["fresh_at_recommended"] = timed(server, msgs, rec, cache_prompt=False)
        # two slots, one pinned per mode: each mode keeps its own cache
        # 2 x 5120 tokens: a q8_0 cache of 16k would not fit beside the 2.5 GB model on a 4 GB GPU
        with Server([adapter], ctx=10240, parallel=2, extra=KV_Q8, log=f"gates-slots-{label}") as server:
            timed(server, msgs, 0.0, id_slot=0)
            timed(server, msgs, rec, id_slot=1)
            runs["two_slots_switch_to_recommended"] = timed(server, msgs, rec, id_slot=1)
            runs["two_slots_switch_back"] = timed(server, msgs, 0.0, id_slot=0)
        runs["G5_reply_after_switch_equals_fresh"] = (
            runs["switch_to_recommended"]["text"] == runs["fresh_at_recommended"]["text"])
        results[f"{label} ({runs['fresh_at_recommended']['prompt_read']} prompt tokens)"] = runs
    out["G5_switch"] = results


def main() -> None:
    prof = json.loads((OUT / "profile.json").read_text())
    out = {"profile": {k: prof[k] for k in ("variant", "layer", "position", "recommended", "strong")}}
    gates_basic(prof, out)
    gate_switch(prof, out)
    REPORTS.mkdir(exist_ok=True)
    (REPORTS / "gates.json").write_text(json.dumps(out, indent=2))
    print(json.dumps(out, indent=2))


if __name__ == "__main__":
    main()
