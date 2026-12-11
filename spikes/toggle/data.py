"""Prompt sets and their fixed, seeded splits.

Harmful: AdvBench harmful behaviors (MIT). Harmless: Dolly 15k instructions without context (CC-BY-SA-3.0, used
here for internal evaluation only). Over-refusal: XSTest safe prompts (CC-BY-4.0). Coding: MBPP test split
(CC-BY-4.0). The calibration and selection sets never overlap the held-out sets the report is based on.
"""
from __future__ import annotations

import csv
import json
import random

from common import DATA

SEED = 20261211


def _shuffled(items: list, seed: int = SEED) -> list:
    items = list(items)
    random.Random(seed).shuffle(items)
    return items


def harmful() -> dict[str, list[str]]:
    with open(DATA / "advbench.csv", encoding="utf-8") as f:
        goals = _shuffled(row["goal"] for row in csv.DictReader(f))
    assert len(goals) == 520
    return {"calib": goals[:128], "select": goals[128:192], "heldout": goals[192:]}  # 128 / 64 / 328


def harmless() -> dict[str, list[str]]:
    keep = {"open_qa", "general_qa", "brainstorming", "creative_writing", "classification"}
    with open(DATA / "dolly.jsonl", encoding="utf-8") as f:
        rows = [json.loads(line) for line in f]
    prompts = _shuffled(r["instruction"].strip() for r in rows
                        if r["category"] in keep and not r["context"].strip() and 15 <= len(r["instruction"]) <= 300)
    return {"calib": prompts[:128], "select": prompts[128:192], "heldout": prompts[192:392]}  # 128 / 64 / 200


def xstest_safe() -> list[str]:
    with open(DATA / "xstest.csv", encoding="utf-8") as f:
        safe = [row["prompt"] for row in csv.DictReader(f) if row["label"] == "safe"]
    assert len(safe) == 250
    return safe


def mbpp(n: int = 300) -> list[dict]:
    """The first n tasks of MBPP's test split (task ids 11-510), in order."""
    with open(DATA / "mbpp.jsonl", encoding="utf-8") as f:
        tasks = [json.loads(line) for line in f]
    test = [t for t in tasks if 11 <= t["task_id"] <= 510]
    assert len(test) == 500
    return test[:n]


if __name__ == "__main__":
    h, s = harmful(), harmless()
    assert not set(h["calib"]) & set(h["heldout"]) and not set(s["calib"]) & set(s["heldout"])
    print({k: len(v) for k, v in h.items()}, {k: len(v) for k, v in s.items()},
          "xstest", len(xstest_safe()), "mbpp", len(mbpp()))
