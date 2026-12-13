// Shows what the model writes. Markdown is parsed into tokens and drawn with ordinary elements, so nothing in a reply
// (or in a file it quotes) can become markup of the app. While a reply is being written everything grows in place: what
// is on screen keeps its elements, so you can select and copy from it at any time, and only new words appear.
import { marked, type Token, type Tokens } from "marked";
import { createEffect, createMemo, createSignal, For, Index, on, Show, untrack, type JSX } from "solid-js";
import { born } from "./beat";
import { askLink, CopyButton } from "./controls";
import { highlight } from "./highlight";
import { Icon } from "./Icon";

/** A piece of text and the elements around it; `key` names them, to see whether two pieces are the same */
type Piece = { t: string; key: string; wrap: ((c: JSX.Element) => JSX.Element)[] };

const link = (href: string) => (c: JSX.Element) => (
  <a role="link" tabindex="0" data-tip={href} onClick={() => askLink(href)} onKeyDown={(e) => e.key === "Enter" && void askLink(href)}>
    {c}
  </a>
);

/** Inline markup as a flat list, by word or in whole runs. */
function pieces(tokens: Token[], byWord: boolean, key = "", wrap: Piece["wrap"] = []): Piece[] {
  const out: Piece[] = [];
  const inside = (t: Token, name: string, f: Piece["wrap"][0]) => out.push(...pieces((t as Tokens.Strong).tokens, byWord, `${key}/${name}`, [...wrap, f]));
  for (const t of tokens) {
    switch (t.type) {
      case "strong": inside(t, "b", (c) => <strong>{c}</strong>); break;
      case "em": inside(t, "i", (c) => <em>{c}</em>); break;
      case "del": inside(t, "s", (c) => <s>{c}</s>); break;
      case "link": inside(t, t.href, link(t.href)); break;
      case "codespan": out.push({ t: t.text, key: `${key}/code`, wrap: [...wrap, (c) => <code>{c}</code>] }); break;
      case "br": out.push({ t: "\n", key: "br", wrap: [() => <br />] }); break;
      case "image": out.push({ t: t.text || t.href, key, wrap }); break;
      default: {
        if ("tokens" in t && t.tokens) { out.push(...pieces(t.tokens, byWord, key, wrap)); break; }
        const text = ("text" in t ? (t.text as string) : t.raw) ?? "";
        for (const w of byWord ? text.split(/(?<=\s)/) : [text]) out.push({ t: w, key, wrap });
      }
    }
  }
  return out;
}

const draw = (w: Piece): JSX.Element => w.wrap.reduceRight<JSX.Element>((c, f) => f(c), w.t);

/** Runs when nothing is selected, at once or later: drawing text anew would take the selection away. */
function unselected(f: () => void) {
  const free = () => document.getSelection()?.isCollapsed ?? true;
  if (free()) return f();
  const again = () => free() && (document.removeEventListener("selectionchange", again), f());
  document.addEventListener("selectionchange", again);
}

function Inline(p: { tokens?: Token[]; live?: boolean }) {
  // what hasn't changed stays the same object, and with it its place on the page
  const list = (byWord: boolean) => createMemo<Piece[]>((old) => pieces(p.tokens ?? [], byWord).map((w, i) => (old[i]?.t === w.t && old[i].key === w.key ? old[i] : w)), []);
  const whole = () => <For each={list(false)()}>{draw}</For>;
  if (!untrack(() => p.live)) return whole();
  // growing: each word has its own element, so that new ones can appear one by one. Afterwards it becomes plain text
  const [done, setDone] = createSignal(false);
  createEffect(() => !p.live && unselected(() => setDone(true)));
  const words = list(true);
  return (
    <Show when={done()} fallback={<Index each={words()}>{(w) => <span class="w" ref={born}>{draw(w())}</span>}</Index>}>
      {whole()}
    </Show>
  );
}

/** Text that grows, mostly at its end. Only what differs is replaced, so a selection in the rest of it stays. */
export function Growing(p: { text: string }) {
  const node = document.createTextNode(untrack(() => p.text));
  createEffect(on(() => p.text, (now) => {
    const old = node.data;
    let same = now.startsWith(old) ? old.length : 0;
    if (!same) while (same < old.length && old[same] === now[same]) same++;
    if (same < old.length || same < now.length) node.replaceData(same, old.length - same, now.slice(same));
  }, { defer: true }));
  return node;
}

export function Code(p: { text: string; lang?: string; live?: boolean; name?: string }) {
  const [html, setHtml] = createSignal<string | null>(null);
  createEffect(() => {
    const { text, lang } = p;
    if (p.live || !lang) return;
    void highlight(text, lang).then((h) => h && unselected(() => p.text === text && setHtml(h)));
  });
  return (
    <div class="code selectable" classList={{ live: p.live }}>
      <header>
        <span>{p.name ?? p.lang ?? "text"}</span>
        <CopyButton text={() => p.text} />
      </header>
      <Show when={html()} fallback={<pre><Growing text={p.text} /></pre>}>
        {/* highlight.js escapes the text; its output holds nothing but <span class="hljs-…"> */}
        <pre innerHTML={html()!} />
      </Show>
    </div>
  );
}

function Block(p: { token: Token; live?: boolean }) {
  // only another kind of block is another element; the content of the same kind grows inside it
  const kind = createMemo(() => { const t = p.token; return t.type === "heading" ? `h${Math.min(4, t.depth)}` : t.type === "list" ? (t.ordered ? "ol" : "ul") : t.type; });
  const body = () => <Inline tokens={("tokens" in p.token ? p.token.tokens : undefined) ?? [p.token]} live={p.live} />;
  const make = (k: string): JSX.Element => {
    switch (k) {
      case "space":
      case "def": return null;
      case "h1": return <h1>{body()}</h1>;
      case "h2": return <h2>{body()}</h2>;
      case "h3": return <h3>{body()}</h3>;
      case "h4": return <h4>{body()}</h4>;
      case "hr": return <hr />;
      case "text": return body();
      case "html": return <p>{p.token.raw}</p>; // shown as the text it is
      case "code": { const t = () => p.token as Tokens.Code; return <Code text={t().text} lang={(t().lang ?? "").split(/\s/)[0] || undefined} live={p.live} />; }
      case "blockquote": return <blockquote><Blocks tokens={(p.token as Tokens.Blockquote).tokens ?? []} live={p.live} /></blockquote>;
      case "ol":
      case "ul": {
        const list = () => p.token as Tokens.List;
        const items = () => (
          <Index each={list().items}>
            {(i, n) => (
              <li classList={{ task: i().task }}>
                <Show when={i().task}>
                  <span class="box" classList={{ done: i().checked }}><Show when={i().checked}><Icon name="check" /></Show></span>
                </Show>
                <Blocks tokens={i().tokens} live={p.live && n === list().items.length - 1} />
              </li>
            )}
          </Index>
        );
        return k === "ol" ? <ol style={{ "--start": Number(list().start || 1) - 1 }}>{items()}</ol> : <ul>{items()}</ul>;
      }
      case "table": {
        const table = () => p.token as Tokens.Table;
        return (
          <div class="table">
            <table>
              <thead><tr><Index each={table().header}>{(c) => <th><Inline tokens={c().tokens} /></th>}</Index></tr></thead>
              <tbody><Index each={table().rows}>{(r) => <tr><Index each={r()}>{(c) => <td><Inline tokens={c().tokens} /></td>}</Index></tr>}</Index></tbody>
            </table>
          </div>
        );
      }
      default: return <p>{body()}</p>;
    }
  };
  return <Show when={kind()} keyed>{(k) => untrack(() => make(k))}</Show>;
}

/** Blocks by position. One whose text is the same is not looked at again. */
function Blocks(p: { tokens: Token[]; live?: boolean }) {
  const tokens = createMemo<Token[]>((old) => p.tokens.map((t, i) => (old[i]?.type === t.type && old[i].raw === t.raw ? old[i] : t)), []);
  return <Index each={tokens()}>{(token, i) => <Block token={token()} live={!!p.live && i === tokens().length - 1} />}</Index>;
}

export function Markdown(p: { text: string; live?: boolean }) {
  return (
    <div class="prose selectable">
      <Blocks tokens={marked.lexer(p.text, { gfm: true })} live={p.live} />
    </div>
  );
}
