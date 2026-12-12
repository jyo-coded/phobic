import type * as C from "@core";
import { For, Show, type JSX } from "solid-js";
import { Icon } from "./Icon";

/** A file's change with line numbers, the changed words marked. */
export function DiffView(p: { diff: C.Diff; head?: JSX.Element }) {
  const d = () => p.diff;
  return (
    <div class="diff">
      <Show when={p.head !== undefined} fallback={
        <header>
          <Icon name={d().status === "created" ? "file-plus" : d().status === "deleted" ? "file-x" : "file-pen"} small />
          <span class="mono cut">{d().path}</span>
          <span class="num"><span class="plus">+{d().added}</span> <span class="minus">−{d().removed}</span></span>
        </header>
      }>{p.head}</Show>
      <Show when={!d().binary} fallback={<div class="say">This file is not text, so its change can't be shown here.</div>}>
        <Show when={d().hunks.length} fallback={<div class="say">{d().status === "created" ? "The new file is empty." : "Only line endings or spaces at the end changed."}</div>}>
          <div class="lines selectable">
            <div class="grid">
              <For each={d().hunks}>
                {(h, i) => (
                  <>
                    <Show when={i() > 0}><div class="gap" /></Show>
                    <For each={h.lines}>
                      {(l) => {
                        const k = l.tag === "+" ? "add" : l.tag === "-" ? "del" : "";
                        return (
                          <>
                            <div class={`no ${k}`}>{l.new ?? l.old}</div>
                            <div class={`ln ${k}`}><For each={l.parts}>{([hot, t]) => (hot ? <mark>{t}</mark> : t)}</For></div>
                          </>
                        );
                      }}
                    </For>
                  </>
                )}
              </For>
            </div>
          </div>
          <Show when={d().cut}><div class="say">The rest is not shown: this change is very long.</div></Show>
        </Show>
      </Show>
    </div>
  );
}
