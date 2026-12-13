// Small controls used everywhere.
import { createEffect, createSignal, For, onCleanup, onMount, Show, type JSX } from "solid-js";
import { Portal } from "solid-js/web";
import { act, app, dismiss, toast } from "../state";
import { lifting } from "./beat";
import { Icon, type IconName } from "./Icon";
import { tips } from "./tip";

export function IconButton(p: { icon: IconName; label: string; onClick?: (e: MouseEvent) => void; small?: boolean; on?: boolean; disabled?: boolean; class?: string }) {
  return (
    <button class={`icon ${p.small ? "small" : ""} ${p.class ?? ""}`} classList={{ on: p.on }} aria-label={p.label} data-tip={p.label} disabled={p.disabled} onClick={(e) => p.onClick?.(e)}>
      <Icon name={p.icon} small={p.small} />
    </button>
  );
}

export function Toggle(p: { on: boolean; label: string; onChange: (on: boolean) => void; ember?: boolean; disabled?: boolean }) {
  return <button class="switch" classList={{ ember: p.ember }} role="switch" aria-checked={p.on} aria-label={p.label} disabled={p.disabled} onClick={() => p.onChange(!p.on)} />;
}

export function Choice<T extends string>(p: { value: T; options: [T, string, IconName?][]; label: string; onChange: (v: T) => void }) {
  return (
    <div class="choice" role="radiogroup" aria-label={p.label}>
      <For each={p.options}>
        {([v, text, icon]) => (
          <button role="radio" aria-checked={p.value === v} classList={{ on: p.value === v }} onClick={() => p.onChange(v)}>
            <Show when={icon}><Icon name={icon!} small /></Show>
            {text}
          </button>
        )}
      </For>
    </div>
  );
}

export type MenuItem = { label: string; more?: string; icon?: IconName; run: () => void; on?: boolean; bad?: boolean; disabled?: boolean } | "line" | { title: string };

/** A menu next to what opened it. Stays inside the window, closes on Escape or a click elsewhere, arrow keys move. */
export function Menu(p: { at: HTMLElement | { x: number; y: number }; items: MenuItem[]; onClose: () => void; up?: boolean }) {
  let el!: HTMLDivElement;
  const buttons = () => [...el.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
  onMount(() => {
    const r = p.at instanceof HTMLElement ? p.at.getBoundingClientRect() : { left: p.at.x, right: p.at.x, top: p.at.y, bottom: p.at.y };
    const { offsetWidth: w, offsetHeight: h } = el;
    const up = p.up || r.bottom + h + 8 > innerHeight;
    el.style.left = `${Math.max(8, Math.min(r.left, innerWidth - w - 8))}px`;
    el.style.top = `${Math.max(8, up ? r.top - h - 6 : r.bottom + 5)}px`;
    el.style.setProperty("--from", up ? "bottom" : "top");
    const back = document.activeElement as HTMLElement | null;
    (buttons().find((b) => b.dataset.on) ?? buttons()[0])?.focus({ preventScroll: true });
    const away = (e: Event) => !el.contains(e.target as Node) && p.onClose();
    const key = (e: KeyboardEvent) => {
      const all = buttons(), i = all.indexOf(document.activeElement as HTMLButtonElement);
      if (e.key === "Escape" || e.key === "Tab") p.onClose();
      else if (e.key === "ArrowDown") all[(i + 1) % all.length]?.focus();
      else if (e.key === "ArrowUp") all[(i - 1 + all.length) % all.length]?.focus();
      else return;
      e.preventDefault();
      e.stopPropagation();
    };
    setTimeout(() => addEventListener("pointerdown", away, true));
    addEventListener("keydown", key, true);
    addEventListener("blur", p.onClose);
    onCleanup(() => {
      removeEventListener("pointerdown", away, true);
      removeEventListener("keydown", key, true);
      removeEventListener("blur", p.onClose);
      if (document.activeElement === document.body || el.contains(document.activeElement)) back?.focus({ preventScroll: true });
    });
  });
  return (
    <Portal>
      <div class="menu" ref={el} role="menu">
        <For each={p.items}>
          {(i) =>
            i === "line" ? <hr /> : "title" in i ? <div class="label" classList={{ say: i.title.length > 60 }}>{i.title}</div> : (
              <button role="menuitem" classList={{ bad: i.bad }} disabled={i.disabled} data-on={i.on || undefined} onClick={() => { p.onClose(); i.run(); }}>
                <Show when={i.icon}><Icon name={i.icon!} small /></Show>
                <span>{i.label}<Show when={i.more}><span class="more">{i.more}</span></Show></span>
                <Show when={i.on}><Icon name="check" small class="tick" /></Show>
              </button>
            )
          }
        </For>
      </div>
    </Portal>
  );
}

/** A button that opens a menu. `tip` explains it; without one its label does */
export function MenuButton(p: { items: () => MenuItem[]; class?: string; label: string; tip?: string; up?: boolean; children: JSX.Element; onOpen?: (open: boolean) => void; disabled?: boolean }) {
  const [at, setAt] = createSignal<HTMLElement | null>(null);
  createEffect(() => p.onOpen?.(!!at()));
  return (
    <>
      <button class={p.class} aria-label={p.label} data-tip={p.tip ?? p.label} aria-haspopup="menu" aria-expanded={!!at()} disabled={p.disabled} onClick={(e) => { e.stopPropagation(); setAt(at() ? null : e.currentTarget); }}>{p.children}</button>
      <Show when={at()}><Menu at={at()!} up={p.up} items={p.items()} onClose={() => setAt(null)} /></Show>
    </>
  );
}

/** One of several values. */
export function Pick<T extends string | number>(p: { value: T; options: [T, string][]; label: string; onChange: (v: T) => void }) {
  const text = () => p.options.find(([v]) => v === p.value)?.[1] ?? String(p.value);
  return (
    <MenuButton class="field pick" label={`${p.label}: ${text()}`} tip="" items={() => p.options.map(([v, label]) => ({ label, on: v === p.value, run: () => p.onChange(v) }))}>
      <span class="cut">{text()}</span><Icon name="chevron-down" small />
    </MenuButton>
  );
}

/** A part of a page: its name, what it is about, and what belongs to it in one card. `bare` leaves the card away. */
export function Part(p: { name: JSX.Element; about?: JSX.Element; side?: JSX.Element; bare?: boolean; children?: JSX.Element }) {
  return (
    <section class="part">
      <header><h2>{p.name}</h2>{p.side}</header>
      <Show when={p.about}><p class="sub">{p.about}</p></Show>
      <div classList={{ card: !p.bare }}>{p.children}</div>
    </section>
  );
}

/** One setting: what it is on the left, its control on the right. */
export function Setting(p: { name: string; about?: JSX.Element; off?: boolean; children?: JSX.Element }) {
  return (
    <div class="set" classList={{ off: p.off }}>
      <div class="about"><div>{p.name}</div><Show when={p.about}><p>{p.about}</p></Show></div>
      {p.children}
    </div>
  );
}

/** The edge between two parts of the window: drag it, use the arrow keys, or double-click for the usual width. */
export function Grip(p: { label: string; value: number; usual: number; min: number; max: () => number; /** Which way makes it wider: 1 right, -1 left */ way: 1 | -1; onChange: (px: number, done: boolean) => void }) {
  let from: [number, number] | null = null;
  const to = (px: number, done: boolean) => p.onChange(Math.round(Math.max(p.min, Math.min(p.max(), px))), done);
  const end = () => { if (!from) return; from = null; delete document.documentElement.dataset.sizing; to(p.value, true); };
  const keys = (e: KeyboardEvent) => {
    const step = e.shiftKey ? 64 : 16, next = { ArrowLeft: p.value - step * p.way, ArrowRight: p.value + step * p.way, Home: p.min, End: p.max(), Enter: p.usual }[e.key];
    if (next !== undefined) { e.preventDefault(); to(next, true); }
  };
  return (
    <div class="grip" role="separator" tabindex="0" aria-orientation="vertical" aria-label={p.label} aria-valuenow={Math.round(p.value)} aria-valuemin={p.min} aria-valuemax={Math.round(p.max())}
      onPointerDown={(e) => { if (e.button) return; e.currentTarget.setPointerCapture(e.pointerId); from = [e.clientX, Math.min(p.value, p.max())]; document.documentElement.dataset.sizing = ""; }}
      onPointerMove={(e) => from && to(from[1] + (e.clientX - from[0]) * p.way, false)} onPointerUp={end} onLostPointerCapture={end}
      onDblClick={() => to(p.usual, true)} onKeyDown={keys} />
  );
}

export function CopyButton(p: { text: () => string; label?: string }) {
  const [done, setDone] = createSignal(false);
  return (
    <IconButton small icon={done() ? "check" : "copy"} label={p.label ?? "Copy"} onClick={() => {
      void navigator.clipboard.writeText(p.text()).then(() => { setDone(true); setTimeout(() => setDone(false), 1400); });
    }} />
  );
}

export const Pulse = () => <span class="pulse" aria-hidden="true"><i ref={lifting(0)} /><i ref={lifting(12)} /><i ref={lifting(6)} /></span>;

// -------------------------------------------------------------------- questions

type Question = { title: string; text: string; yes: string; bad?: boolean; other?: string; done: (a: "yes" | "other" | "no") => void };
const [question, setQuestion] = createSignal<Question | null>(null);

export function ask(q: Omit<Question, "done">): Promise<"yes" | "other" | "no"> {
  return new Promise((r) => setQuestion({ ...q, done: (a) => { setQuestion(null); r(a); } }));
}

/** Text from a model can hold any address: show where a link really goes before opening it. */
export async function askLink(href: string) {
  if (!/^https?:\/\//i.test(href)) return toast(`This is not a web address: ${href}`);
  const a = await ask({ title: "Open this address in your browser?", text: href, yes: "Open", other: "Copy" });
  if (a === "yes") void act("open_link", { url: href });
  if (a === "other") void navigator.clipboard.writeText(href).then(() => toast("Address copied."));
}

/** A menu opened by something that is not part of the interface, such as an extra */
const [popup, setPopup] = createSignal<{ at: { x: number; y: number }; items: MenuItem[] } | null>(null);
export const openMenu = (at: { x: number; y: number }, items: MenuItem[]) => void setPopup({ at, items });

export function Dialogs() {
  return (
    <>
      <div class="tip" id="tip" role="tooltip" ref={tips} />
      <Show when={popup()} keyed>{(m) => <Menu at={m.at} items={m.items} onClose={() => setPopup(null)} />}</Show>
      <Show when={question()}>
        {(q) => {
          let yes!: HTMLButtonElement;
          onMount(() => yes.focus());
          return (
            <div class="veil" onPointerDown={(e) => e.target === e.currentTarget && q().done("no")} onKeyDown={(e) => e.key === "Escape" && q().done("no")}>
              <div class="dialog" role="alertdialog" aria-label={q().title}>
                <h2>{q().title}</h2>
                <p>{q().text}</p>
                <div class="row">
                  <button class="btn quiet" onClick={() => q().done("no")}>Cancel</button>
                  <Show when={q().other}><button class="btn" onClick={() => q().done("other")}>{q().other}</button></Show>
                  <button ref={yes} class="btn" classList={{ main: !q().bad, bad: q().bad }} onClick={() => q().done("yes")}>{q().yes}</button>
                </div>
              </div>
            </div>
          );
        }}
      </Show>
      <div class="toasts" role="status">
        <For each={app.toasts}>
          {(t) => (
            <div class="toast">
              <Show when={t.bad}><Icon name="circle-alert" small class="minus" /></Show>
              <span class="selectable">{t.text}</span>
              <Show when={t.action}><button class="btn small" onClick={() => { dismiss(t.id); t.action!.run(); }}>{t.action!.label}</button></Show>
              <IconButton small icon="x" label="Close" onClick={() => dismiss(t.id)} />
            </div>
          )}
        </For>
      </div>
    </>
  );
}

// -------------------------------------------------------------------- words for numbers

export const gb = (mb: number) => `${(mb / 1024).toFixed(mb < 10240 ? 1 : 0)} GB`;
export const secs = (ms: number) => (ms < 950 ? `${(ms / 1000).toFixed(1)} s` : ms < 59_500 ? `${Math.round(ms / 1000)} s` : `${Math.floor(ms / 60_000)} min ${Math.round((ms % 60_000) / 1000)} s`);
export const bytes = (n: number) => (n < 1024 ? `${n} B` : n < 1_048_576 ? `${(n / 1024).toFixed(0)} KB` : `${(n / 1_048_576).toFixed(1)} MB`);
export const many = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;

export function ago(ms: number): string {
  const s = (Date.now() - ms) / 1000;
  if (s < 60) return "now";
  if (s < 3600) return `${Math.floor(s / 60)} min`;
  if (s < 86_400) return `${Math.floor(s / 3600)} h`;
  if (s < 7 * 86_400) return `${Math.floor(s / 86_400)} d`;
  return new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short" });
}
