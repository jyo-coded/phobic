// Choosing a theme: a button in the message box, the box that opens from it, and all of them at once for the settings.
// The box works like the command line of an editor: type to filter, the arrow keys show each theme at once, Enter keeps
// it, Escape brings back the old one.
import { css, themes, type Theme } from "./themes.ts";

export type Choice = { now: () => Theme; /** Shows it, without keeping it */ show: (t: Theme) => void; keep: (t: Theme) => void };

export const make = (tag: string, name: string, ...inside: (Node | string)[]) => { const e = document.createElement(tag); if (name) e.className = name; e.append(...inside); return e; };
const set = (e: Element, all: Record<string, string>) => { for (const [k, v] of Object.entries(all)) e.setAttribute(k, v); };
const swatch = (t: Theme) => { const s = make("span", "eye-swatch", ...t.code.map((c) => { const b = make("i", ""); b.style.background = css(c); return b; })); s.setAttribute("aria-hidden", "true"); return s; };

const ROWS = 8, ROW = 26, buttons = new Set<HTMLElement>();

/** The button in the message box. Returns how to take it away. */
export function button(el: HTMLElement, choice: Choice) {
  const b = make("button", "chip eye-theme") as HTMLButtonElement;
  set(b, { type: "button", "aria-haspopup": "dialog", "aria-expanded": "false" });
  b.onclick = () => open(choice, b);
  buttons.add(b);
  el.append(b);
  paint(choice.now());
  return () => { buttons.delete(b); b.remove(); };
}
/** Shows the theme in use on the buttons and in the settings. */
export function paint(t: Theme) {
  for (const b of buttons) { b.replaceChildren(swatch(t), make("span", "name", t.name)); set(b, { "aria-label": `Theme: ${t.name}`, "data-tip": "Change the theme" }); }
  for (const b of document.querySelectorAll<HTMLElement>(".eye-all button")) set(b, { "aria-checked": String(b.dataset.name === t.name), tabindex: b.dataset.name === t.name ? "0" : "-1" }); // one stop for the keyboard, then the arrow keys
}

/** All themes side by side. */
export function all(el: HTMLElement, choice: Choice) {
  const box = make("div", "eye-all", ...themes.map((t) => {
    const b = make("button", "", swatch(t), make("span", "name", t.name));
    set(b, { type: "button", role: "radio", "data-name": t.name });
    b.style.cssText = `background:${css(t.bg)};color:${css(t.fg)};--edge:${css(t.fg, 0.22)};--mark:${css(t.fg)}`;
    b.onclick = () => choice.keep(t);
    return b;
  }));
  set(box, { role: "radiogroup", "aria-label": "Theme" });
  box.onkeydown = (e) => {
    const d = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key], list = [...box.children] as HTMLElement[], i = list.indexOf(document.activeElement as HTMLElement);
    if (d && i >= 0) { e.preventDefault(); list[(i + d + list.length) % list.length].focus(); }
  };
  el.append(box);
  paint(choice.now());
  return () => box.remove();
}

let shut: ((keep: boolean) => void) | null = null;
/** Closes the box if it is open. */
export const close = () => shut?.(false);

/** Opens the box above the button, or in the middle when there is none. */
export function open(choice: Choice, at: HTMLElement | null = [...buttons].find((b) => b.isConnected) ?? null) {
  if (shut) return shut(true);
  const first = choice.now(), back = document.activeElement as HTMLElement | null, gone = new AbortController();
  const input = make("input", "") as HTMLInputElement, list = make("div", "list"), count = make("span", "count"), box = make("div", "eye-pick", make("span", "what", "colorscheme"), make("label", "ask", ":", input), list, count);
  let found = themes, i = Math.max(0, themes.indexOf(first)), rest = 0;
  set(box, { role: "dialog", "aria-label": "Theme" });
  set(list, { role: "listbox", id: "eye-themes", "aria-label": "Themes" });
  set(input, { role: "combobox", "aria-expanded": "true", "aria-controls": "eye-themes", "aria-autocomplete": "list", "aria-label": "Filter the themes", spellcheck: "false", autocomplete: "off" });

  const mark = () => {
    [...list.children].forEach((r, n) => { r.classList.toggle("at", n === i); r.setAttribute("aria-selected", String(n === i)); });
    const row = list.children[i] as HTMLElement | undefined;
    if (row) { input.setAttribute("aria-activedescendant", row.id); list.scrollTop = (i - ROWS / 2 + 1) * ROW; } else input.removeAttribute("aria-activedescendant");
    count.textContent = `${found.length ? i + 1 : 0}/${found.length}`;
  };
  const go = (n: number) => { i = n; mark(); if (found[i]) choice.show(found[i]); };
  const fill = () => {
    list.replaceChildren(...(found.length ? found.map((t) => {
      const r = make("div", "row", make("i", "here", "›"), make("span", "name", t.name), swatch(t), make("span", "light", t.light ? "light" : ""));
      set(r, { role: "option", id: `eye-theme-${t.name}` });
      r.onpointerenter = (e) => { if (e.pointerType !== "touch") { clearTimeout(rest); rest = window.setTimeout(() => { i = found.indexOf(t); choice.show(t); mark2(); }, 140); } };
      r.onclick = () => { i = found.indexOf(t); choice.show(t); shut?.(true); };
      return r;
    }) : [make("div", "none", "no match")]));
    mark();
  };
  /** The same without scrolling: under the pointer the list must not move */
  const mark2 = () => { const top = list.scrollTop; mark(); list.scrollTop = top; };

  shut = (keep) => {
    shut = null;
    clearTimeout(rest);
    gone.abort();
    box.remove();
    at?.setAttribute("aria-expanded", "false");
    if (keep && found[i]) choice.keep(found[i]); else choice.show(first);
    back?.isConnected && back !== document.body ? back.focus({ preventScroll: true }) : at?.focus({ preventScroll: true });
  };
  input.oninput = () => {
    const was = found[i], w = input.value.trim().toLowerCase();
    found = themes.filter((t) => t.name.includes(w));
    i = Math.max(0, w ? 0 : found.indexOf(was));
    fill();
    if (found[i]) choice.show(found[i]);
  };
  box.onkeydown = (e) => {
    const n = found.length, d = { ArrowDown: 1, ArrowUp: -1, Tab: e.shiftKey ? -1 : 1, PageDown: ROWS, PageUp: -ROWS }[e.key];
    if (e.key === "Escape") shut?.(false);
    else if (e.key === "Enter") shut?.(n > 0);
    else if (d && n) go(Math.abs(d) > 1 ? Math.max(0, Math.min(n - 1, i + d)) : (i + d + n) % n);
    else if (!d) return;
    e.preventDefault();
    e.stopPropagation();
  };
  addEventListener("pointerdown", (e) => !box.contains(e.target as Node) && !at?.contains(e.target as Node) && shut?.(true), { capture: true, signal: gone.signal });
  addEventListener("blur", () => shut?.(true), { signal: gone.signal });

  document.body.append(box);
  fill();
  const r = at?.getBoundingClientRect(), w = box.offsetWidth, h = box.offsetHeight;
  box.style.left = `${Math.round(Math.max(8, Math.min(innerWidth - w - 8, r ? r.right - w + 6 : (innerWidth - w) / 2)))}px`;
  box.style.top = `${Math.round(Math.max(8, r ? (r.top - h - 14 > 8 ? r.top - h - 14 : r.bottom + 10) : (innerHeight - h) / 2.6))}px`;
  mark();
  at?.setAttribute("aria-expanded", "true");
  input.focus({ preventScroll: true });
}
