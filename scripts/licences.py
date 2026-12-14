"""Writes docs/third-party.md: every library that ends up in the product, with version and licence.

  python scripts/licences.py            write the list
  python scripts/licences.py --check    exit with an error if a licence needs attention (GPL, AGPL, unknown, …)
  python scripts/licences.py --texts phobic-cli,phobic-sandbox FILE
                                        writes the licence texts of everything in these programs: they ship with them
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


def rust(roots=None, whole=False):
    meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1"], cwd=ROOT, capture_output=True, check=True, encoding="utf-8").stdout)
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    ours = list(meta["workspace_members"])
    start = [i for i in ours if roots is None or packages[i]["name"] in roots]
    seen, stack = set(start), list(start)
    while stack:  # what is linked in: normal dependencies, not build tools or test helpers
        for d in nodes[stack.pop()]["deps"]:
            if any(k["kind"] is None for k in d["dep_kinds"]) and d["pkg"] not in seen:
                seen.add(d["pkg"])
                stack.append(d["pkg"])
    used = [packages[i] for i in seen - set(ours)]
    if whole:
        return [(p["name"], p["version"], p["license"] or "see file", Path(p["manifest_path"]).parent) for p in used]
    return sorted({(p["name"], p["version"], p["license"] or "see file") for p in used})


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


def texts(roots, out):
    """Each different text once, with the libraries it belongs to."""
    found, silent = {}, []
    libraries = rust(roots, True)
    if "phobic-desktop" in roots:
        libraries += [(n, v, l, ROOT / "crates/desktop/ui/node_modules" / n) for n, v, l in web()]
    for name, version, licence, folder in libraries:
        files = sorted(f for f in folder.iterdir() if f.is_file() and re.match(r"(?i)(licen[cs]e|copying|notice|unlicense|copyright)", f.name))
        if not files:
            silent.append(f"{name} {version}: {licence}")
        for f in files:
            found.setdefault(f.read_text(encoding="utf-8", errors="replace").strip(), []).append(f"{name} {version}")
    rule = "=" * 100
    parts = [(ROOT / "packages/eye/NOTICE.md").read_text(encoding="utf-8").strip(), (ROOT / "packages/eye/fonts/OFL.txt").read_text(encoding="utf-8").strip(), (ROOT / "assets/studio/LICENSE-AdvBench.txt").read_text(encoding="utf-8").strip()]
    parts += [", ".join(sorted(set(who))) + "\n\n" + text for text, who in sorted(found.items(), key=lambda x: sorted(x[1])[0].lower())]
    if silent:
        parts.append("These libraries name their licence but bring no text of their own. The standard texts of these licences are among those above.\n\n" + "\n".join(sorted(silent)))
    Path(out).write_text(f"Libraries, themes and fonts in this program, with their licences.\n\n{rule}\n" + f"\n\n{rule}\n".join(parts) + "\n", encoding="utf-8")
    print(f"{len(libraries)} libraries, {len(found)} texts, {len(silent)} without a text of their own")


def main():
    if "--texts" in sys.argv:
        i = sys.argv.index("--texts")
        return texts(sys.argv[i + 1].split(","), sys.argv[i + 2])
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
        "Every one allows closed-source, commercial use. The licence texts themselves ship with each package as `LICENCES.txt` (the notice obligation of MIT, BSD and Apache-2.0); `scripts/package.ps1` writes them.", "",
    ]
    for title, rows in (("Rust", r), ("Web interface", w)):
        lines += [f"## {title}", "", "| Library | Version | Licence |", "|---|---|---|"] + [f"| {n} | {v} | {l} |" for n, v, l in rows] + [""]
    (ROOT / "docs/third-party.md").write_text("\n".join(lines), encoding="utf-8")
    print(f"{len(r)} + {len(w)} libraries, {len(bad)} need attention")


if __name__ == "__main__":
    main()
