// Shows what the model writes. Markdown is parsed into tokens and drawn with ordinary elements, so nothing in a reply
// (or in a file it quotes) can become markup of the app. While a reply is being written only its last block is redrawn,
// and new words fade in.
import { marked, type Token, type Tokens } from "marked";
import { createMemo, createResource, For, Index, Match, Show, Switch, untrack, type JSX } from "solid-js";
import { askLink, CopyButton } from "./controls";
import { highlight } from "./highlight";
import { Icon } from "./Icon";

type Word = { t: string; wrap: ((c: JSX.Element) => JSX.Element)[] };

const link = (href: string) => (c: JSX.Element) => (
  <a title={href} onClick={() => askLink(href)}>
    {c}
  </a>
);

/** Inline markup flattened into words, each with the elements around it. */
function words(tokens: Token[], wrap: Word["wrap"] = []): Word[] {
  const out: Word[] = [];
  for (const t of tokens) {
    switch (t.type) {
      case "strong": out.push(...words(t.tokens!, [...wrap, (c) => <strong>{c}</strong>])); break;
      case "em": out.push(...words(t.tokens!, [...wrap, (c) => <em>{c}</em>])); break;
      case "del": out.push(...words(t.tokens!, [...wrap, (c) => <s>{c}</s>])); break;
      case "link": out.push(...words(t.tokens!, [...wrap, link(t.href)])); break;
      case "codespan": out.push({ t: t.text, wrap: [...wrap, (c) => <code>{c}</code>] }); break;
      case "br": out.push({ t: "\n", wrap: [() => <br />] }); break;
      case "image": out.push({ t: t.text || t.href, wrap }); break;
      default:
        if ("tokens" in t && t.tokens) out.push(...words(t.tokens, wrap));
        else for (const w of (("text" in t ? (t.text as string) : t.raw) ?? "").split(/(?<=\s)/)) out.push({ t: w, wrap });
    }
  }
  return out;
}

const draw = (w: Word): JSX.Element => w.wrap.reduceRight<JSX.Element>((c, f) => f(c), w.t);

function Inline(p: { tokens?: Token[]; live?: boolean }) {
  return (
    <Show when={p.live} fallback={<For each={words(p.tokens ?? [])}>{draw}</For>}>
      {/* by position: words already on screen keep their element, so only new ones fade in */}
      <Index each={words(p.tokens ?? [])}>{(w) => <span class="w">{draw(w())}</span>}</Index>
    </Show>
  );
}

export function Code(p: { text: string; lang?: string; live?: boolean; name?: string }) {
  const [html] = createResource(
    () => (!p.live && p.lang ? { text: p.text, lang: p.lang } : null),
    (a) => highlight(a.text, a.lang),
  );
  return (
    <div class="code selectable">
      <header>
        <span>{p.name ?? p.lang ?? "text"}</span>
        <CopyButton text={() => p.text} />
      </header>
      <Show when={html()} fallback={<pre>{p.text}</pre>}>
        {/* highlight.js escapes the text; its output holds nothing but <span class="hljs-…"> */}
        <pre innerHTML={html()!} />
      </Show>
    </div>
  );
}

function Block(p: { token: Token; live?: boolean }): JSX.Element {
  const t = p.token;
  const inline = "tokens" in t ? t.tokens : undefined;
  switch (t.type) {
    case "space":
    case "def":
      return null;
    case "heading": {
      const body = <Inline tokens={inline} live={p.live} />;
      return t.depth === 1 ? <h1>{body}</h1> : t.depth === 2 ? <h2>{body}</h2> : t.depth === 3 ? <h3>{body}</h3> : <h4>{body}</h4>;
    }
    case "code":
      return <Code text={t.text} lang={(t.lang ?? "").split(/\s/)[0] || undefined} live={p.live} />;
    case "blockquote":
      return <blockquote><Blocks tokens={t.tokens ?? []} live={p.live} /></blockquote>;
    case "hr":
      return <hr />;
    case "list": {
      const list = t as Tokens.List;
      const items = () => (
        <For each={list.items}>
          {(i, n) => (
            <li classList={{ task: i.task }}>
              <Show when={i.task}>
                <span class="box" classList={{ done: i.checked }}><Show when={i.checked}><Icon name="check" /></Show></span>
              </Show>
              <Blocks tokens={i.tokens} live={p.live && n() === list.items.length - 1} />
            </li>
          )}
        </For>
      );
      return list.ordered ? <ol style={{ "--start": Number(list.start || 1) - 1 }}>{items()}</ol> : <ul>{items()}</ul>;
    }
    case "table": {
      const table = t as Tokens.Table;
      return (
        <div class="table">
          <table>
            <thead><tr><For each={table.header}>{(c) => <th><Inline tokens={c.tokens} /></th>}</For></tr></thead>
            <tbody><For each={table.rows}>{(r) => <tr><For each={r}>{(c) => <td><Inline tokens={c.tokens} /></td>}</For></tr>}</For></tbody>
          </table>
        </div>
      );
    }
    case "text":
      return <Inline tokens={inline ?? [t]} live={p.live} />;
    case "html":
      return <p>{t.raw}</p>; // shown as the text it is
    default:
      return <p><Inline tokens={inline ?? [t]} live={p.live} /></p>;
  }
}

/** Blocks by position. A finished block is drawn once; the last one of a growing text is updated in place. */
function Blocks(p: { tokens: Token[]; live?: boolean }) {
  return (
    <Index each={p.tokens}>
      {(token, i) => {
        const live = () => !!p.live && i === p.tokens.length - 1;
        // a paragraph or heading can grow word by word; other kinds are redrawn when their text changes
        const grows = createMemo(() => live() && (token().type === "paragraph" || token().type === "heading" || token().type === "text"));
        const key = createMemo(() => (grows() ? token().type : `${live()}${token().raw}`));
        return (
          <Switch>
            <Match when={grows()}>
              <Dynamic token={token()} />
            </Match>
            <Match when={key()} keyed>{(_) => untrack(() => <Block token={token()} live={live()} />)}</Match>
          </Switch>
        );
      }}
    </Index>
  );
}

function Dynamic(p: { token: Token }) {
  const body = () => <Inline tokens={("tokens" in p.token ? p.token.tokens : undefined) ?? [p.token]} live />;
  return (
    <Switch fallback={<p>{body()}</p>}>
      <Match when={p.token.type === "text"}>{body()}</Match>
      <Match when={p.token.type === "heading"}><h3>{body()}</h3></Match>
    </Switch>
  );
}

export function Markdown(p: { text: string; live?: boolean }) {
  const tokens = createMemo(() => marked.lexer(p.text, { gfm: true }));
  return (
    <div class="prose selectable">
      <Blocks tokens={tokens()} live={p.live} />
    </div>
  );
}
