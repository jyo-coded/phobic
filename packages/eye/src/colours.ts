// What colour the eye has. All of it comes from one file that the command line reads, too: assets/eye.json.
import type { Stance } from "@core";
import type { RGB } from "./eye.ts";
import file from "../../../assets/eye.json" with { type: "json" };

type Ground = "dark" | "paper";
type Both = Record<Ground, RGB>;
export type Iris = "green" | "amber" | "grey";
const modes = file.modes as unknown as Record<Stance, { iris: Iris; heat: number; flare: Both; light: Both }>;
const irises = file.irises as unknown as Record<Iris, Record<Ground, [number, RGB][]>>;

const ground = (dark: boolean): Ground => (dark ? "dark" : "paper");
/** The colour for a state of the refusal switch. `heat`: how far the iris goes to its flare while that state lasts */
export const of = (s: Stance, dark: boolean) => { const m = modes[s]; return { iris: m.iris, heat: m.heat, flare: m.flare[ground(dark)], light: m.light[ground(dark)] }; };

/** An iris from the pupil to the rim in 65 steps, looked up instead of mixed for every character. */
export function ramp(iris: Iris, dark: boolean): Float32Array {
  const out = new Float32Array(65 * 3), stops = irises[iris][ground(dark)];
  for (let i = 0; i <= 64; i++) {
    const k = Math.max(1, stops.findIndex(([at]) => at >= i / 64)), [a, b] = [stops[k - 1], stops[k]], f = (i / 64 - a[0]) / (b[0] - a[0]);
    for (let c = 0; c < 3; c++) out[i * 3 + c] = a[1][c] + (b[1][c] - a[1][c]) * f;
  }
  return out;
}
