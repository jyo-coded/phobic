// One slow clock for everything small that moves: words that come up, the spinner, the strokes while the model works.
// As CSS animations they would have the whole window drawn at the full rate of the screen: at 144 Hz a single small
// spinner took half a processor core that way (docs/benchmarks.md). When nothing moves, the clock stands still.
type Move = (el: HTMLElement, n: number) => unknown;
const calm = matchMedia("(prefers-reduced-motion: reduce)"), all = new Map<HTMLElement, { move: Move; n: number }>();
let clock = 0;

/** Calls `move` now and then 20 times a second, until it returns false, its element has left the page, or you stop it. */
export function beat(el: HTMLElement, move: Move): () => void {
  if (!calm.matches && move(el, 0) !== false) all.set(el, { move, n: 0 });
  if (all.size) clock ||= window.setInterval(() => {
    for (const [el, it] of all) if (!el.isConnected || it.move(el, ++it.n) === false) all.delete(el);
    if (!all.size) { clearInterval(clock); clock = 0; }
  }, 50);
  return () => void all.delete(el);
}

/** Between two values and back in 1.8 s, as a text that only changes ten times a second */
const swing = (n: number, a: number, b: number) => (a + (b - a) * (0.5 - 0.5 * Math.cos(((n >> 1) / 9) * Math.PI))).toFixed(2);

export const turning = (el: HTMLElement) => beat(el, (e, n) => { e.style.rotate = `${((n >> 1) * 36) % 360}deg`; });
export const lifting = (from: number) => (el: HTMLElement) => beat(el, (e, n) => { e.style.scale = `1 ${swing(n + from, 0.35, 1)}`; });
export const breathing = (el: HTMLElement) => { const stop = beat(el, (e, n) => { e.style.opacity = swing(n, 1, 0.45); }); return () => { stop(); el.style.opacity = ""; }; };
/** A new word comes up in three steps; the looks are in the style sheet */
export const born = (el: HTMLElement) => beat(el, (e, n) => (n < 3 ? (e.dataset.age = String(n)) : (delete e.dataset.age, false)));
