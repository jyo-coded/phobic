// node --test packages/eye/test/
import assert from "node:assert/strict";
import { test } from "node:test";
import { contrast, hue, MEANING, themes, tokens } from "../src/themes.ts";

test("all 28 themes are there", () => {
  assert.equal(themes.length, 28);
  assert.equal(new Set(themes.map((t) => t.name)).size, 28);
  assert.deepEqual(themes.filter((t) => t.light).map((t) => t.name), ["harbor", "roseofdune", "thegreek", "whitegold"]);
  for (const t of themes) assert.ok(t.code.length === 6 && t.rest.length >= 6 && [t.bg, t.fg, t.accent, ...t.code, ...t.rest].every((c) => c.length === 3 && c.every((v) => v >= 0 && v <= 255)), t.name);
});

test("everything can be read in every theme, on every background", () => {
  for (const t of themes) {
    const k = tokens(t);
    for (const on of ["sheet", "raised", "lifted"] as const) {
      assert.ok(contrast(k.ink, k[on]) >= 7, `${t.name}: text on ${on}`);
      for (const c of ["ink-2", "ink-3", "accent", "ok", "need", "bad", "ember", "code-kw", "code-str", "code-num", "code-fn", "code-type", "code-com"] as const)
        assert.ok(contrast(k[c], k[on]) >= 4.5, `${t.name}: ${c} on ${on} has only ${contrast(k[c], k[on]).toFixed(2)}`);
    }
  }
});

test("green, yellow, red and orange keep their meaning", () => {
  for (const t of themes) {
    const k = tokens(t);
    for (const [name, [from, to]] of Object.entries(MEANING)) {
      const [h, s] = hue(k[name as keyof typeof MEANING]);
      assert.ok(s > 0.16 && ((h >= from - 6 && h <= to + 6) || (h + 360 >= from - 6 && h + 360 <= to + 6)), `${t.name}: ${name} has the hue ${Math.round(h)} (${s.toFixed(2)})`);
    }
  }
});
