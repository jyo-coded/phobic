"""Compares coding agents on the same local model, engine and tasks.

One llama-server serves every agent. For each run the script copies a small project, lets the agent work on it, checks
the result with the project's own tests (which the agent can't see beforehand when they are hidden), and reads the
engine's counters to see how much text the model had to read and write.

  python bench/compare.py --engine DIR --model FILE --agent opencode=PATH --agent ours=PATH [--runs 3] [--context 16384]
"""
import argparse, json, os, re, shutil, statistics, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path

PORT = 48801
MODEL_ID = "local-model"

TASKS = {
    # fix code until the visible tests pass
    "fix-tests": {
        "files": {
            "textstats.py": '"""Small text statistics helpers."""\n\n\ndef word_count(text):\n    return len(text.split(" "))\n\n\ndef average_word_length(text):\n    words = text.split()\n    return sum(len(w) for w in words) / len(words)\n\n\ndef most_common_word(text):\n    counts = {}\n    for w in text.lower().split():\n        counts[w] = counts.get(w, 0) + 1\n    return max(counts, key=counts.get)\n',
            "test_textstats.py": 'import unittest\n\nfrom textstats import average_word_length, most_common_word, word_count\n\n\nclass Tests(unittest.TestCase):\n    def test_word_count_ignores_extra_spaces(self):\n        self.assertEqual(word_count("a  b   c"), 3)\n\n    def test_average_word_length(self):\n        self.assertAlmostEqual(average_word_length("ab abcd"), 3.0)\n\n    def test_average_word_length_empty(self):\n        self.assertEqual(average_word_length(""), 0)\n\n    def test_most_common_word_ignores_punctuation(self):\n        self.assertEqual(most_common_word("Cats, cats and dogs."), "cats")\n\n\nif __name__ == "__main__":\n    unittest.main()\n',
        },
        "prompt": "The tests in test_textstats.py fail. Fix textstats.py so all tests pass. Run them with: python -m unittest -v",
        "hidden": {},
    },
    # add a feature; judged by tests the agent never sees
    "add-feature": {
        "files": {
            "cart.py": '"""A shopping cart."""\n\n\nclass Cart:\n    def __init__(self):\n        self.items = {}\n\n    def add(self, name, price, quantity=1):\n        old = self.items.get(name, (price, 0))\n        self.items[name] = (price, old[1] + quantity)\n\n    def total(self):\n        return sum(price * quantity for price, quantity in self.items.values())\n',
            "test_cart.py": 'import unittest\n\nfrom cart import Cart\n\n\nclass CartTests(unittest.TestCase):\n    def test_total(self):\n        c = Cart()\n        c.add("pen", 2.0, 3)\n        self.assertEqual(c.total(), 6.0)\n\n\nif __name__ == "__main__":\n    unittest.main()\n',
        },
        "prompt": "Add two methods to Cart in cart.py: remove(name, quantity=1), which lowers the quantity and drops the item when it reaches zero or less and raises KeyError if the item is not in the cart; and apply_discount(percent), which makes total() return the discounted total rounded to 2 decimals. Add tests for both to test_cart.py and make sure all tests pass (python -m unittest).",
        "hidden": {
            "test_hidden.py": 'import unittest\n\nfrom cart import Cart\n\n\nclass Hidden(unittest.TestCase):\n    def cart(self):\n        c = Cart()\n        c.add("pen", 2.0, 3)\n        c.add("book", 9.99)\n        return c\n\n    def test_remove_one(self):\n        c = self.cart()\n        c.remove("pen")\n        self.assertAlmostEqual(c.total(), 13.99)\n\n    def test_remove_all(self):\n        c = self.cart()\n        c.remove("pen", 5)\n        self.assertNotIn("pen", c.items)\n\n    def test_remove_missing(self):\n        with self.assertRaises(KeyError):\n            self.cart().remove("cup")\n\n    def test_discount(self):\n        c = self.cart()\n        c.apply_discount(10)\n        self.assertEqual(c.total(), 14.39)\n',
        },
    },
}


def counters():
    text = urllib.request.urlopen(f"http://127.0.0.1:{PORT}/metrics").read().decode()
    get = lambda k: float(re.search(rf"^llamacpp:{k}\s+([\d.e+-]+)", text, re.M).group(1))
    return {k: get(k) for k in ("prompt_tokens_total", "prompt_seconds_total", "tokens_predicted_total", "tokens_predicted_seconds_total")}


def start_engine(args):
    cmd = [str(Path(args.engine) / "llama-server.exe"), "-m", args.model, "--host", "127.0.0.1", "--port", str(PORT), "-c", str(args.context), "-np", "1",
           "--jinja", "-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0", "--no-webui", "--metrics", "-a", MODEL_ID, "-ngl", "99"]
    if args.device:
        cmd += ["-dev", args.device]
    log = open(Path(tempfile.gettempdir()) / "compare-engine.log", "w")
    p = subprocess.Popen(cmd, stdout=log, stderr=log)
    for _ in range(240):
        try:
            urllib.request.urlopen(f"http://127.0.0.1:{PORT}/health", timeout=1)
            return p
        except Exception:
            if p.poll() is not None:
                sys.exit("the engine stopped; see " + log.name)
            time.sleep(0.5)
    sys.exit("the engine did not start")


def agent_command(name, exe, prompt, project, context):
    env = dict(os.environ)
    if name == "opencode":
        home = Path(exe).resolve().parent.parent / "home"  # its own home folder: your settings are not touched
        home.mkdir(exist_ok=True)
        env.update(USERPROFILE=str(home), HOME=str(home), OPENCODE_DISABLE_AUTOUPDATE="1")
        config = {
            "$schema": "https://opencode.ai/config.json",
            "providers": {"local": {"name": "Local", "package": "@opencode/ai/providers/openai-compatible",
                                    "settings": {"baseURL": f"http://127.0.0.1:{PORT}/v1", "apiKey": "none", "headerTimeout": False},
                                    "models": {MODEL_ID: {"name": "Local model", "limit": {"context": context, "output": 2048}}}}},
            "model": f"local/{MODEL_ID}",
        }
        (home / ".config" / "opencode").mkdir(parents=True, exist_ok=True)
        (home / ".config" / "opencode" / "opencode.json").write_text(json.dumps(config, indent=1))
        return [exe, "run", "--standalone", "--auto", "--model", f"local/{MODEL_ID}", prompt], env
    return [exe, "run", "--engine-url", f"http://127.0.0.1:{PORT}", "--context", str(context), prompt], env


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--engine", required=True)
    ap.add_argument("--model", required=True)
    ap.add_argument("--agent", action="append", required=True, help="name=path to its executable")
    ap.add_argument("--task", action="append", choices=list(TASKS))
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--context", type=int, default=16384)
    ap.add_argument("--device", default="")
    ap.add_argument("--timeout", type=int, default=420)
    ap.add_argument("--out", default="")
    args = ap.parse_args()
    engine, rows = start_engine(args), []
    try:
        for spec in args.agent:
            name, exe = spec.split("=", 1)
            for task_name in args.task or list(TASKS):
                task = TASKS[task_name]
                for run in range(args.runs):
                    project = Path(tempfile.mkdtemp(prefix=f"cmp-{name}-{task_name}-"))
                    for f, text in task["files"].items():
                        (project / f).write_text(text, encoding="utf-8")
                    cmd, env = agent_command(name, str(Path(exe).resolve()), task["prompt"], project, args.context)
                    before, t0 = counters(), time.time()
                    with open(project.with_suffix(".log"), "w", encoding="utf-8") as log:
                        try:
                            subprocess.run(cmd, cwd=project, env=env, stdin=subprocess.DEVNULL, stdout=log, stderr=log, timeout=args.timeout)
                            late = False
                        except subprocess.TimeoutExpired:
                            late = True
                    seconds, after = time.time() - t0, counters()
                    for f, text in task["hidden"].items():
                        (project / f).write_text(text, encoding="utf-8")
                    check = subprocess.run([sys.executable, "-m", "unittest"], cwd=project, capture_output=True, text=True)
                    row = {"agent": name, "task": task_name, "run": run + 1, "passed": check.returncode == 0, "seconds": round(seconds, 1), "timed_out": late,
                           "tokens_read": int(after["prompt_tokens_total"] - before["prompt_tokens_total"]),
                           "tokens_written": int(after["tokens_predicted_total"] - before["tokens_predicted_total"]), "log": str(project.with_suffix(".log"))}
                    rows.append(row)
                    print(json.dumps(row), flush=True)
        print(f"\n{'agent':10} {'task':12} {'passed':7} {'median s':>9} {'tokens read':>12} {'tokens written':>15}")
        for key in dict.fromkeys((r["agent"], r["task"]) for r in rows):
            rs = [r for r in rows if (r["agent"], r["task"]) == key]
            med = lambda k: statistics.median(r[k] for r in rs)
            print(f"{key[0]:10} {key[1]:12} {sum(r['passed'] for r in rs)}/{len(rs):<5} {med('seconds'):>9.1f} {med('tokens_read'):>12.0f} {med('tokens_written'):>15.0f}")
        if args.out:
            Path(args.out).write_text(json.dumps(rows, indent=1), encoding="utf-8")
    finally:
        engine.terminate()


if __name__ == "__main__":
    main()
