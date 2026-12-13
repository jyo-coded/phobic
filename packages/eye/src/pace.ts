// One rhythm for everything that moves: all of it is drawn in the same pictures, at most about 72 a second. If each thing
// went at its own pace, a fast screen would have the whole window drawn anew 144 times a second, for nothing you could see.
const waiting = new Map<object, (t: number) => void>();
let last = -Infinity, timer = 0, frame = 0;

function draw(t: number) {
  [frame, last] = [0, t];
  const all = [...waiting.values()];
  waiting.clear();
  for (const f of all) f(t);
}

/** Calls `f` with the next picture. However often the same thing asks, it is called once. */
export function next(thing: object, f: (t: number) => void) {
  waiting.set(thing, f);
  if (frame || timer) return;
  const rest = 11 - (performance.now() - last); // the second refresh of a 144 Hz screen, every one of a 60 Hz screen
  if (rest > 1) timer = window.setTimeout(() => { timer = 0; frame = requestAnimationFrame(draw); }, rest);
  else frame = requestAnimationFrame(draw);
}

export function forget() {
  waiting.clear();
  clearTimeout(timer);
  cancelAnimationFrame(frame);
  timer = frame = 0;
}
