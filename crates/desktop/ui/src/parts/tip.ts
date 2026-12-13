// Explains what the pointer or the keyboard rests on, for everything with data-tip. It is one element for the whole
// window, so it always has the colours of the look, never takes a click, and goes away as soon as you do something.
// data-cut: only when the text doesn't fit. "Hide the sidebar (Ctrl+B)" shows the keys as keys.
const WAIT = 420;
let box: HTMLElement, on: Element | null = null, timer = 0, left = -Infinity, pointer = 0;

function hide() {
  clearTimeout(timer);
  if (box.dataset.on) left = performance.now();
  delete box.dataset.on;
  if (on?.getAttribute("aria-describedby") === "tip") on.removeAttribute("aria-describedby");
  on = null;
}

function show() {
  const el = on as HTMLElement | null, text = el?.getAttribute("data-tip");
  if (!el?.isConnected || !text || el.getAttribute("aria-expanded") === "true" && el.ariaHasPopup || (el.hasAttribute("data-cut") && el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight + 2)) return;
  const [, words, keys] = text.match(/^([^]*?)(?: \(((?:Ctrl|Shift|Alt|Esc|Enter)[^)]*)\))?$/)!;
  box.replaceChildren(words, ...(keys?.split("+").map((k) => Object.assign(document.createElement("kbd"), { textContent: k })) ?? []));
  if (text !== el.getAttribute("aria-label")) el.setAttribute("aria-describedby", "tip");
  // beside it, never on it: below what is in the upper half of the window, above the rest
  const r = el.getBoundingClientRect(), w = box.offsetWidth, h = box.offsetHeight, below = r.bottom + 8, above = r.top - h - 8;
  const y = (r.top + r.bottom < innerHeight && below + h < innerHeight - 8) || above < 8 ? below : above;
  const x = r.width > 260 && pointer ? pointer : r.left + r.width / 2;
  box.style.transform = `translate(${Math.round(Math.max(8, Math.min(innerWidth - w - 8, x - w / 2)))}px, ${Math.round(y)}px)`;
  box.dataset.on = "";
  timer = window.setTimeout(function look() { if (!el.isConnected || !el.getClientRects().length) hide(); else timer = window.setTimeout(look, 250); }, 250);
}

function over(target: EventTarget | null, wait: number) {
  const el = target instanceof Element ? target.closest("[data-tip]") : null;
  if (el === on) return;
  hide();
  on = el;
  if (el) timer = window.setTimeout(show, performance.now() - left < 300 ? 0 : wait);
}

export function tips(el: HTMLElement) {
  box = el;
  addEventListener("pointerover", (e) => { if (e.pointerType === "touch") return; pointer = e.clientX; over(e.target, WAIT); });
  document.documentElement.addEventListener("pointerleave", hide);
  addEventListener("focusin", (e) => (e.target as Element).matches(":focus-visible") && !(e.target as Element).matches("input, textarea") && ((pointer = 0), over(e.target, WAIT)));
  for (const t of ["pointerdown", "keydown", "scroll", "wheel", "blur", "resize"]) addEventListener(t, hide, { capture: true, passive: true });
}
