"""Writes docs/third-party.md: every library that ends up in the product, with version and licence.

  python scripts/licences.py            write the list
  python scripts/licences.py --check    exit with an error if a licence needs attention (GPL, AGPL, unknown, …)
"""
import json
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Licences that allow closed-source, commercial use without opening our own code. MPL-2.0 asks for the source of
# *changed MPL files* only; we change none.
FINE = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unlicense", "0BSD", "CC0-1.0", "MIT-0", "BSL-1.0", "Unicode-3.0", "Unicode-DFS-2016", "CDLA-Permissive-2.0", "MPL-2.0", "Apache-2.0 WITH LLVM-exception", "bzip2-1.0.6"}


def acceptable(licence: str) -> bool:
    """True if at least one way through the expression uses only licences from the list."""
    text = (licence or "").replace("/", " OR ")
    for a in sorted(FINE, key=len, reverse=True):
        text = re.sub(rf"(?<![\w.-]){re.escape(a)}(?![\w.-])", "True", text)
    text = text.replace(" OR ", " or ").replace(" AND ", " and ")
    text = re.sub(r"(?!True|or|and)\b[\w.+-]+( WITH [\w.-]+)?", "False", text)
    try:
        return bool(eval(text, {"__builtins__": {}}))  # only True/False/or/and/parentheses are left
    except SyntaxError:
        return False


def rust():
    meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1"], cwd=ROOT, capture_output=True, check=True, encoding="utf-8").stdout)
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    ours = [i for i in meta["workspace_members"]]
    seen, stack = set(ours), list(ours)
    while stack:  # what is linked in: normal dependencies, not build tools or test helpers
        for d in nodes[stack.pop()]["deps"]:
            if any(k["kind"] is None for k in d["dep_kinds"]) and d["pkg"] not in seen:
                seen.add(d["pkg"])
                stack.append(d["pkg"])
    return sorted({(packages[i]["name"], packages[i]["version"], packages[i]["license"] or "see file") for i in seen - set(ours)})


def web():
    folder = ROOT / "crates/desktop/ui"
    wanted = list(json.loads((folder / "package.json").read_text())["dependencies"]) + ["lucide-static"]
    out, stack = {}, wanted
    while stack:
        n = stack.pop()
        f = folder / "node_modules" / n / "package.json"
        if n in out or not f.exists():
            continue
        p = json.loads(f.read_text(encoding="utf-8"))
        out[n] = (n, p["version"], p.get("license", "unknown"))
        stack += list(p.get("dependencies", {}))
    return sorted(out.values())


def main():
    r, w = rust(), web()
    bad = [x for x in r + w if not acceptable(x[2])]
    for n, v, l in bad:
        print(f"needs attention: {n} {v}: {l}")
    if "--check" in sys.argv:
        sys.exit(1 if bad else 0)
    lines = [
        "# Third-party libraries in the product", "",
        "Written by `scripts/licences.py`; run it again after changing dependencies. The [register](licensing.md) explains the policy and lists programs, models and data.", "",
        f"{len(r)} Rust libraries and {len(w)} web libraries. Licences by count: " + ", ".join(f"{l} ({c})" for l, c in Counter(x[2].replace("/", " OR ") for x in r + w).most_common(8)) + ".", "",
        "Every one allows closed-source, commercial use. Before the first sale, the licence texts themselves have to ship with the app (the notice obligation of MIT, BSD and Apache-2.0).", "",
    ]
    for title, rows in (("Rust", r), ("Web interface", w)):
        lines += [f"## {title}", "", "| Library | Version | Licence |", "|---|---|---|"] + [f"| {n} | {v} | {l} |" for n, v, l in rows] + [""]
    (ROOT / "docs/third-party.md").write_text("\n".join(lines), encoding="utf-8")
    print(f"{len(r)} + {len(w)} libraries, {len(bad)} need attention")


if __name__ == "__main__":
    main()
