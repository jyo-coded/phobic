# Open-source coding-agent harnesses and desktop/CLI architectures for a local-model coding agent (state as of 11 Dec 2026)

Research date: 2026-12-11. Source labels: **[primary]** = the project's own repo, docs, or official blog. **[secondary]** = third-party article or aggregator. **[anecdote]** = a single user's blog or test with small N. **[snippet]** = seen only in a search-result summary; the page itself was not opened, so treat it as lower confidence. Older information is dated inline.

## 1. OpenCode (github.com/anomalyco/opencode, formerly sst/opencode)

### Takeaway
OpenCode is MIT-licensed and moves very fast: v2.5.1 shipped on 9 Dec 2026, at roughly 9 releases a week. Since 2.0 (announced 13 Oct 2026), it runs as a shared local service. That service is reported to run on Node rather than Bun. The TUI, web UI, and the Electron desktop app (moved off Tauri in Apr 2026) all connect to it, and an in-process SDK is also available. The V2 server-plugin API has most of the seams a security layer needs: a permission `evaluate` hook that can deny, tool `execute.before`/`after`, a shell `create.before` hook that can rewrite env, and raw `http.request` body hooks. Its permission engine is an ordered rule list with a built-in Bash/Zsh/sh/PowerShell command scanner. Problems for our goals: a heavy runtime (Node + Electron), APIs that change and break often (so a fork is expensive to maintain), Ollama's ≥64k-context guidance, and no published size for its system prompt plus tools.

### Cited Findings
**Identity, license, version, cadence**
- License MIT. The repo shows 232.4k stars, 31.9k forks and 882 watchers (captured Dec 2026). [primary] — [GitHub anomalyco/opencode](https://github.com/anomalyco/opencode)
- **Current version: v2.5.1**, marked "Latest" and dated 9 Dec 2026. Recent releases: v2.5.0 (9 Dec: one shared connection per remote MCP server), v2.4.6 (8 Dec: "managed policy to disable remote access"), v2.4.5 (4 Dec), v2.4.4 (3 Dec: "custom model responses in HTTP hooks"). Ten releases landed between 3 and 10 Dec 2026, about 9 a week, and the release list runs to 92 pages. [primary] — [Releases](https://github.com/anomalyco/opencode/releases)
- A new **"opencode-native"** line (0.1.0-preview.1 to .5, 8–10 Dec 2026) is described as the "first preview of the Rust terminal client". It bundles the opencode 2.5.x server. Its notes include "Lower memory use and faster opens" (preview.2) and "Bounded session history; lower idle CPU and memory" (preview.3). [primary] — [Releases](https://github.com/anomalyco/opencode/releases)
- V2 install paths:
  - `curl -fsSL https://opencode.ai/v2/install | bash`
  - `npm i -g @opencode/cli@latest`
  - `brew install anomalyco/tap/opencode-v2`
  - Desktop: `brew install --cask opencode-desktop` (marked BETA)
  - Built-in agents are `build` (full access) and `plan` (read-only). [primary] — [README](https://github.com/anomalyco/opencode)
- OpenCode 2.0 was announced on 13 Oct 2026, and the changelog listed **2.0.29** on 14 Oct 2026. [secondary] — [aiidelist, 14 Oct 2026](https://aiidelist.com/blog/opencode-2-0-release-code-mode-background-agents.md)
- The official migration doc says the only intentional breaking changes in V2 are the server API and the plugin API. At the time, the docs called V2 "beta". [snippet] — [opencode.ai/v2/docs/migrate-v1](https://opencode.ai/v2/docs/migrate-v1/)
- The AUR package "opencode-desktop 1.18.18-1" suggests the 1.x line reached at least 1.18.x. [snippet] — [AUR](https://aur.archlinux.org/packages/opencode-desktop)

**Architecture, runtime, desktop, TUI**
- OpenCode uses "a TypeScript client-server model": the TUI and web UI talk to a server over HTTP. In the old Tauri app, the bundled CLI ran `opencode serve` at startup, which acted as a sidecar. [primary; post by an OpenCode desktop developer] — [dev.to "Moving OpenCode Desktop to Electron" (19 Apr 2026)](https://dev.to/brendonovich/moving-opencode-desktop-to-electron-4hip)
- **The desktop app moved from Tauri to Electron (Apr 2026).** The post gives these reasons:
  - On macOS and Linux, Tauri's WebKit had "worse performance than Chromium when rendering our app", plus style inconsistencies.
  - The bundled-CLI sidecar "impacted startup time, and occasionally just failed (despite @LukeParkerDev's best efforts on Windows)".
  - The team "wanted to move from Bun to Node for other reasons", which made it attractive to run the server inside Electron's Node process.
  - The choice "has nothing to do with either Tauri or Electron being innately 'better' or 'faster'".
  - On bundle size: "Yeah, it's a trade-off we're willing to make."
  - The post gives no size or RAM numbers. — same source
- The earlier desktop app was Tauri 2 (Rust) with a SolidJS front end. This is historical, from third-party mirror docs. [secondary] — [DeepWiki mirror](https://deepwiki.com/tencent-source/opencode/2.3.2-desktop-application)
- In 2.0, terminal, web, desktop and script clients all connect to one central local service, which listens on localhost by default. `opencode pair` generates a short-lived login link. `@opencode/client` connects to a running service. `@opencode/sdk` embeds the runtime in the host app and routes calls in memory, with no HTTP listener. [secondary] — [aiidelist](https://aiidelist.com/blog/opencode-2-0-release-code-mode-background-agents.md)
- Several outlets report that 2.0 replaced Bun with Node, citing memory problems under load. [secondary/snippet] — [KuCoin news flash](https://www.kucoin.com/news/flash/opencode-2-0-major-rewrite-api-overhaul-node-migration-and-electron-desktop-shift), [besthub.dev](https://www.besthub.dev/articles/opencode-2-0-launches-with-breaking-plugin-api-runtime-overhaul-19bc9ec174e8). The team's Electron post above confirms the intent to move to Node. The repo still contains `bun.lock` and `bunfig.toml`. [primary] — [README](https://github.com/anomalyco/opencode)
- Other 2.0 features [secondary] — [aiidelist](https://aiidelist.com/blog/opencode-2-0-release-code-mode-background-agents.md):
  - **Code Mode** is a minimal JS interpreter (`@opencode/codemode`). The agent writes short scripts that call MCP and OpenAPI tools as functions. Scripts get no unrestricted filesystem access, imports, timers or direct `fetch`, and nested tool calls still follow their own permissions.
  - **Background agents:** subagents and long shell commands can run asynchronously (Ctrl+B).
  - The project reports "more than 80 internal plugins", with hot reload.
  - TUI config moved from `tui.json` to `cli.json`.
  - Legacy LSP settings are kept but "do not run language servers".
- **TUI framework: OpenTUI.** Rendering, layout and events run in a Zig core with a C ABI, and app code uses TypeScript bindings with React or Solid. Anomaly built it for OpenCode's rewrite from Go/Bubble Tea to TypeScript, and it "powers OpenCode in production". TypeScript reaches the Zig core through Bun FFI, and `@opentui/core` lists Bun ≥1.3.0 or Node.js. [primary + secondary] — [anomalyco/opentui](https://github.com/anomalyco/opentui), [Better Stack guide](https://betterstack.com/community/guides/scaling-nodejs/opentui-react/)

**Plugin system and hooks (V2)**
- A plugin package can have four parts:
  - Server (`.` or `./server`, using `@opencode/plugin`): adds "tools, hooks, integrations, commands, and agents".
  - TUI (`./tui`).
  - GUI (`./gui-experimental`): runs `setup` in each desktop window and `main` in the desktop app's main process.
  - RPC (`./rpc`).
  - The basic shape is `export default Plugin.define({ id, async setup(ctx) {...} })`. [primary] — [Build a plugin](https://opencode.ai/docs/build/plugins/)
- Plugins are listed under `plugins` in `opencode.json(c)`: npm packages, local directories, `file://` paths, or git sources such as `github:acme/plugin#main`. OpenCode also auto-discovers plugins in `.opencode/plugins/` and `~/.config/opencode/plugins/`, and the CLI has `opencode plugin add|list|check|update|remove`. [primary] — [Plugins](https://opencode.ai/docs/plugins/)
- Server hooks are registered as `ctx.<domain>.hook(name, cb)` [primary] — [Server plugins](https://opencode.ai/docs/build/plugins/server/):
  - **Tools:** `execute.before` exposes `event.tool` and `event.input`. The docs describe it as "Inspect or replace tool input before execution", but show no replacement example. `execute.after` can rewrite `event.result` for completed calls.
  - **Permissions:** `evaluate` reads sessionID, agent, action, resources, metadata and source, and can write `effect` (`allow | ask | deny`) and `message`. "An explicit configured `deny` is final and does not invoke the hook."
  - **Shell:** `create.before` can change `command`, `cwd`, `timeout`, `shell` and `env`. The docs' example sets `event.env.COMPANY_ENV = "development"`.
  - **Sessions:**
    - `prompt`, `fork`, `generate`, `title`, `retry`, `experimental.model.resolve`.
    - `context` exposes the agent-loop request: `system`, `messages`, `tools`, `options`. Examples push extra system text and `delete event.tools.write`.
    - `compaction` exposes `messages` and `result`.
    - `model.request` exposes headers plus request settings.
    - `http.request` / `http.response` expose the raw provider request and response bodies and headers ("one-shot streams").
    - `experimental.ws.*` covers WebSocket handshakes and frames.
    - "Changes affect only the outgoing model call, not persisted history or configuration."
  - **Events:** `ctx.event.subscribe` is observe-only.
  - The docs show no way for `execute.before` to cancel a call. The documented way to deny is the permission `evaluate` hook.
- V1 plugins (before Oct 2026) used typed function keys such as `tool.execute.before` and `tool.execute.after`. V1 plugins do not run unchanged on 2.0. [secondary] — [tessl hooks reference](https://tessl.io/registry/pantheon-ai/opencode-toolkit/files/build-plugins/references/hooks.md), [aiidelist](https://aiidelist.com/blog/opencode-2-0-release-code-mode-background-agents.md)

**Permission system (V2)** [primary] — [Permissions](https://opencode.ai/docs/permissions/)
- **Rule format.** The top-level key is `permissions`, a list of rules, each with `action`, `resource` and `effect` (`allow`, `deny` or `ask`).
  - If no rule matches, the default is `ask`.
  - The **last matching rule wins**. Lower-priority config loads first, then global rules, then agent rules.
  - When an operation touches several resources, any `deny` denies it; otherwise any `ask` asks.
- **Patterns.**
  - `*` matches anything, including `/`, and `?` matches one character.
  - A pattern must match the whole normalized value. Backslashes become slashes, and matching is case-insensitive on Windows.
  - A shell pattern ending in ` *` also matches the bare command, so `git status *` matches `git status`.
- **Actions.** `read`, `edit` (covers edit, write and patch), `glob`, `grep`, `shell` (renamed from `bash`), `subagent` (renamed from `task`), `skill`, `question`, `webfetch`, `websearch`, `external_directory`, `<server>_<tool>` for MCP tools, and `execute` for Code Mode. Denying `execute` removes Code Mode. `doom_loop` and `lsp` are not V2 actions. Plugins can add actions.
- **Shell scanner.** It parses Bash, Zsh, POSIX sh and **PowerShell**, and a compound command can yield several resources.
  - Commands it cannot analyze (malformed syntax, `eval`) fail if any shell `deny` applies.
  - Otherwise they need whole-command approval plus `external_directory` `*`, and that approval cannot be saved as a pattern.
  - The docs warn that shell has full host-user authority.
- **Defaults.**
  - Every agent starts from `{"action":"*","resource":"*","effect":"allow"}`. The only exception is `.env`/`.env.*` reads, which ask; `.env.example` is allowed.
  - Because nothing asks for `external_directory` by default, "outside reads and edits proceed unprompted unless you add a rule".
  - `plan` denies edits except under `~/.opencode/plan`.
- **Agents.** Agent rules are appended after global rules under `agents.<id>.permissions`. A custom subagent uses only its own rules.
- **Approvals.** Clients reply with:
  - `once`;
  - `always`, which saves project-scoped allow rules that never override a deny;
  - `reject`, which rejects all pending requests in the session.
- **Organization `policies`.** These run after the rules and can only turn allow/ask into deny. Global and Console-managed policies override project configuration.

**Local OpenAI-compatible providers and per-request overrides (V2)** [primary] — [Providers](https://opencode.ai/docs/providers/)
- **Built-in local runtimes:**
  - Ollama is auto-discovered at `127.0.0.1:11434`.
  - LM Studio defaults to `127.0.0.1:1234/v1`.
  - vLLM defaults to `127.0.0.1:8000/v1`. Discovered vLLM models "start with tools disabled" because discovery cannot tell whether they support tools.
- **llama-server:** the page has no llama.cpp example. A generic OpenAI-compatible provider is configured with `"package": "@opencode/ai/providers/openai-compatible"`, `settings.baseURL` and a `models` map.
- **Per-request overrides:**
  - Each model or variant can set **`body`** ("JSON fields merged into request bodies"). The docs' example is `"body": { "service_tier": "flex" }` on a variant.
  - Each model or variant can also set `headers` and `settings`.
  - `limit` covers context, input and output token limits.
  - Requests wait up to 5 minutes for response headers by default. `settings.headerTimeout` can be raised or set to `false` for slow local inference.

**Prompt size / local-model fit**
- Ollama's OpenCode page says: "OpenCode requires a context length of 64k or higher." The config shown there is V1-era (`@ai-sdk/openai-compatible`, `npm install -g opencode-ai`). [primary, Ollama] — [docs.ollama.com/integrations/opencode](https://docs.ollama.com/integrations/opencode)
- pi's author wrote (30 Nov 2025, V1 era) that self-hosted models "usually doesn't work well" in harnesses like opencode, blaming the Vercel AI SDK, especially for tool calling. He also called OpenCode's Claude prompt a "cut-down version" of Claude Code's prompt. [secondary/opinion] — [mariozechner.at](https://mariozechner.at/posts/2025-11-30-pi-coding-agent/)

**Branding / forks**
- The README's "Building on OpenCode" section asks projects that use "opencode" in their name to add a README note saying they are not built by the OpenCode team and are "not affiliated with us in any way". I found no separate trademark policy. [primary] — [README](https://github.com/anomalyco/opencode)
- **Kilo CLI** is "a fork of OpenCode, enhanced to work within the Kilo agentic engineering platform", and Kilo says it will contribute fixes upstream. Kilo CLI 1.0 shipped in early Feb 2026; sources disagree on 3 vs 5 Feb. [primary/secondary] — [Kilo README](https://raw.githubusercontent.com/Kilo-Org/kilocode/HEAD/README.md), [Kilo blog](https://blog.kilo.ai/p/kilo-cli), [VentureBeat](https://venturebeat.com/orchestration/kilo-cli-1-0-brings-open-source-vibe-coding-to-your-terminal-with-support)

### Inferences
- **Security fit.** V2 has the right seams: deny through permission `evaluate`, rewrite input through `execute.before`, sanitize env through `shell.create.before`, and audit model traffic through `http.request`. Four caveats:
  - Plugins run in-process inside the same Node service with full privileges. A plugin is not an isolation boundary.
  - The documented way to block a call is the permission hook. Blocking from `execute.before` is undocumented.
  - The shipped default policy is allow-all, with no prompt for outside directories. A product would need to ship its own deny-by-default policy and org `policies`.
  - Code Mode's nested tools enforce their own rules, so `execute` would need to be denied or audited.
- **Forking risk.** About 9 releases a week plus breaking V2 server and plugin APIs mean a hard fork will drift quickly. Kilo's choice to fork rather than plug in shows it is possible, but it requires a funded team.
- **Footprint and local fit.** A Node service plus an Electron desktop, together with Ollama's ≥64k-context guidance, conflicts with our 8–32k context and 16 GB RAM targets. The team's own Rust "opencode-native" client, with notes about lower idle CPU and memory, suggests they also see client footprint as a problem.
- **Useful idea.** Per-variant `body` merging is a clean way to pass llama.cpp-specific fields (sampling, `cache_prompt`, template kwargs) on each request. That llama-server honors each such field has not been verified here.

### Gaps
- I found no measurement of OpenCode V2's system prompt plus tool-schema size in tokens. The only indirect evidence is Ollama's ≥64k recommendation and pi's general claim that "There does not appear to be a need for 10,000 tokens of system prompt" ([mariozechner.at](https://mariozechner.at/posts/2025-11-30-pi-coding-agent/)), which does not name OpenCode.
- Unresolved V2 questions:
  - Whether V2 is still labelled beta in Dec 2026.
  - The exact 2.0.0 GA date.
  - Whether `execute.before` can throw to block a call.
  - Official confirmation of the Bun-to-Node switch: only secondary outlets and the team's stated intent were found.
- I found no RAM or CPU measurements for the V2 service or the Electron desktop app.
- I found no trademark registration or policy beyond the README request.
- One llama.cpp user reported "serious issues" with OpenCode (anomalyco/opencode#23595). [snippet, not verified]

## 2. OpenAI Codex CLI (github.com/openai/codex, Rust)

### Takeaway
Codex is Apache-2.0 and is the richest source of reusable, security-relevant Rust code:
- a Windows sandbox with elevated and restricted-token modes;
- Linux sandbox and bubblewrap crates;
- Starlark `execpolicy` rules;
- `apply-patch`;
- a hook engine;
- a JSON-RPC **App Server**, which is a well-documented template for a daemon shared by CLI and desktop.

It is a poor fit as a llama.cpp-first base. Codex removed the Chat Completions wire API in Feb 2026 and is now Responses-only. Its llama.cpp compatibility is reported as fragile, and its crates are not published to crates.io as libraries, so reuse means vendoring them.

### Cited Findings
**License, status, surfaces**
- License Apache-2.0. The repo shows 138.0k stars, 21.8k forks and 15,074 commits (captured Dec 2026).
  - Surfaces: CLI; IDE extension (VS Code, Cursor, Windsurf); desktop app (`codex app`); Codex Web.
  - Install via npm `@openai/codex`, `brew install --cask codex`, a Windows PowerShell installer, or GitHub Releases.
  - "Sign in with ChatGPT" is recommended; an API key also works. [primary] — [GitHub openai/codex](https://github.com/openai/codex)

**Architecture (codex-core + App Server)**
- From OpenAI's 4 Feb 2026 post [primary] — [OpenAI "Unlocking the Codex harness"](https://openai.com/index/unlocking-the-codex-harness/):
  - "Codex core is both a library where all the agent code lives and a runtime."
  - The App Server is a long-lived process with "a client-friendly, bidirectional JSON-RPC" API. Its parts are a stdio reader, a message processor, a thread manager, and core threads.
  - The VS Code extension and the desktop app launch a pinned, platform-specific App Server binary as a child process over stdio. Web runs the App Server in a container.
  - JetBrains and Xcode also integrate through it, and the TUI is to be refactored onto it.
  - OpenAI first exposed Codex as an MCP server, but "maintaining MCP semantics in a way that made sense for VS Code proved difficult."
  - Primitives: **Item** ("the atomic unit of input/output"), **Turn**, and **Thread** (create, resume, fork, archive).
  - "Codex App Server will be the first-class integration method we maintain moving forward."
- From the App Server docs [primary] — [App Server docs](https://learn.chatgpt.com/docs/app-server) (redirected from developers.openai.com/codex/app-server):
  - Transports: stdio JSONL (`--listen stdio://`, the default); WebSocket (experimental and unsupported); Unix sockets; `--listen off`.
  - Schema generation: `codex app-server generate-ts` and `generate-json-schema`.
  - Server-to-client requests include `item/permissions/requestApproval`, `mcpServer/elicitation/request` and `tool/requestUserInput` (experimental).
  - Other methods: `hooks/list`, `model/list` (takes a `modelProvider`), and `modelProvider/capabilities/read`.
  - The wire format omits the `"jsonrpc":"2.0"` field, and an overloaded server returns error -32001, to be retried with backoff. [snippet]
- `codex-rs` workspace directories, from a partial listing that cut off at `rmcp-client` [primary] — [codex-rs tree](https://github.com/openai/codex/tree/main/codex-rs):
  - App server: `app-server`, `app-server-client`, `app-server-daemon`, `app-server-protocol`, `app-server-transport`, `app-server-remote-client`.
  - Core and providers: `core`, `core-api`, `core-plugins`, `codex-api`, `model-provider`, `models-manager`, `ollama`, `lmstudio`.
  - Execution and sandboxing: `exec`, `exec-server`, `exec-server-protocol`, `execpolicy`, `execpolicy-rules`, `linux-sandbox`, `bwrap`, `mxc-sandbox`, `process-hardening`.
  - Code mode: `code-mode`, `code-mode-host`, `code-mode-protocol`, `code-mode-runtime`.
  - Files and patching: `apply-patch`, `file-search`, `file-system`, `file-watcher`, `git-utils`.
  - Plugins and hooks: `hooks`, `plugin`, `plugin-host`.
  - Networking and observability: `network-policy-types`, `network-proxy`, `responses-api-proxy`, `rmcp-client`, `otel`, `protocol`, and others.
- The TUI is built on ratatui and crossterm, which the maintainers forked for color-query support. Its custom diff/draw terminal descends from ratatui's `Terminal`. [secondary] — [Mintlify Codex TUI architecture](https://www.mintlify.com/openai/codex/architecture/tui), [DeepWiki](https://deepwiki.com/openai/codex/4.1-terminal-user-interface-(tui))

**Hooks (lifecycle)** [primary] — [Codex hooks](https://learn.chatgpt.com/docs/hooks)
- **Events:**
  - Per turn: `PreToolUse`, `PermissionRequest`, `PostToolUse`, `PreCompact`, `PostCompact`, `UserPromptSubmit`, `SubagentStop`, `Stop`.
  - Per model request: `PreModelRequest`, `PostModelRequest`.
  - Session and subagent: `SessionStart`, `SubagentStart`, `SessionEnd`.
  - Interruption: `Interrupt`.
- **Configuration:** `hooks.json` at system (`/etc/codex`), user (`$CODEX_HOME`) or trusted-project (`.codex/`) level, or inline in `config.toml`. Hooks are enabled by default, but each hook definition must be explicitly trusted.
- **PreToolUse coverage:** Bash, `apply_patch`, MCP tools and other local function tools. Hosted tools such as WebSearch are **not** covered.
  - To deny, return `permissionDecision:"deny"` or exit with code 2.
  - To modify, return `updatedInput`.
  - `"ask"` is not supported here.
- **Limits:**
  - The docs say: "Treat tool hooks as a useful guardrail, not a complete enforcement boundary."
  - Some specialized tool paths can opt out of hooks.
  - Matching hooks run concurrently.
  - Async hooks cannot block.
  - Oversized hook output (about 2,500 tokens) is saved to disk and replaced with a preview.

**Exec policy (rules)** [primary] — [Codex rules](https://developers.openai.com/codex/rules)
- `.rules` files are written in Starlark and contain `prefix_rule()` entries with a decision of `allow`, `prompt` or `forbidden`.
- When several rules match, the most restrictive wins (forbidden > prompt > allow).
- Compound commands are evaluated piece by piece: allowing `git add` does not auto-allow `git add . && rm -rf /`.
- Inline `match`/`not_match` examples are validated when the rules load.
- `codex execpolicy check --rules … -- <cmd>` tests how rules apply to a command.
- Locations: user rules in `~/.codex/rules/default.rules`; project rules in `<repo>/.codex/rules/`, loaded only when trusted. Admins can enforce rules from `requirements.toml`.

**Sandboxing**
- **Windows elevated mode** is preferred. It uses dedicated lower-privilege sandbox users, filesystem permission boundaries and firewall rules. Setup needs UAC approval and local user and group creation, which managed machines may block. [primary] — [Codex Windows docs](https://developers.openai.com/codex/windows)
- **Windows unelevated mode** is the fallback. It runs commands under a restricted token derived from the current user, uses ACLs, and has weaker network controls. `requirements.toml` can force elevated-only. [primary] — same source
- An OpenAI engineering post (13 May 2026) explains that write-restricted tokens make each write pass two checks: the user identity and a SID in the token's restricted list. Setup creates a synthetic `sandbox-write` SID that may write only to the working directory's `.codex` and `.agents` folders. [primary] — [OpenAI "Building the Codex Windows sandbox"](https://openai.com/index/building-codex-windows-sandbox/)

**Local/OSS models**
- `--oss` runs against a local Ollama or LM Studio. `oss_provider` (`"ollama"` or `"lmstudio"`) sets the default, and custom providers use `[model_providers.<id>]` with `name` and `base_url` (e.g. `http://localhost:11434/v1`). [primary] — [Codex advanced config](https://developers.openai.com/codex/config-advanced)
- Non-interactive `codex exec` errors out if no provider is set. [snippet] — same source
- **Chat Completions removed.** A maintainer posted in discussion #7782 on 9 Dec 2025 [primary] — [openai/codex discussion #7782](https://github.com/openai/codex/discussions/7782):
  - "Full removal is slated for early February 2026."
  - Reason: chat/completions "has increasingly hampered our ability to improve Codex and deliver new features".
  - Recommended alternatives: LM Studio, "which supports the `responses` API"; Ollama "planning to add support".
  - A 15 Jan 2026 follow-up said chat support "won't be removed until Feb 1".
  - Custom providers must set `wire_api = "responses"`.
- A 2026 write-up says Codex now accepts only `wire_api = "responses"`, and a provider still set to `chat` fails at startup. [secondary] — [dev.to "Codex CLI dropped chat-wire"](https://dev.to/creeta/codex-cli-dropped-chat-wire-opencodex-picks-up-the-routing-2emb)
- **llama.cpp compatibility** is mixed:
  - llama-server exposes `/v1/responses` by converting Responses requests into Chat Completions internally. [snippet] — [simplified.guide](https://www.simplified.guide/codex/llama-cpp-model-use)
  - An Unsloth issue (Apr 2026) reports current Codex sends tool payloads that llama.cpp rejects with "'type' of tool must be 'function'". [snippet] — [unsloth #5141 via goodfirstissue](https://www.goodfirstissue.org/unslothai/unsloth/issues/5141)
  - llama.cpp PR #21174, "server: improve Responses API compliance and Codex CLI compatibility", was still open when indexed. [snippet] — [PR #21174 overview](https://app.semanticdiff.com/gh/ggml-org/llama.cpp/pull/21174/overview)
  - A Japanese blog reports that Codex ≤0.87.0 works with llama.cpp. [anecdote/snippet] — [zenn.dev](https://zenn.dev/robustonian/articles/codex_with_local_llm)
- pi's author describes Codex's tool definitions as "similarly minimal to pi's". [secondary] — [mariozechner.at](https://mariozechner.at/posts/2025-11-30-pi-coding-agent/)

**Crate reusability**
- I found no OpenAI-published crates.io package for `codex-apply-patch` or `codex-execpolicy`. A third-party PyPI package, `codex-apply-patch`, is a fork of OpenAI's tool. [snippet] — [PyPI codex-apply-patch](https://pypi.org/project/codex-apply-patch/)

### Inferences
- **Reuse rather than fork.** Under Apache-2.0 (keep the NOTICE and license headers), the most valuable pieces to vendor, as git dependencies pinned to a commit, are:
  - the Windows sandbox, the most Windows-first-relevant piece;
  - `execpolicy`/`execpolicy-rules` (a Starlark policy plus a command parser);
  - `apply-patch`;
  - `process-hardening`;
  - the App Server protocol design.

  There are about 100 internal crates with no semver promise, so expect API churn.
- **Not a llama.cpp-first base.** As a base product it would mean running a Responses-compat proxy, or depending on llama.cpp's Responses fixes, and fighting GPT-tuned prompts and tools.
- **Hooks are not the enforcement point.** Codex's own docs say hooks are a guardrail, not an enforcement boundary, and hosted tools bypass PreToolUse. A must-intercept-everything security layer therefore belongs in the core tool executor plus an OS sandbox, with hooks only as an extension point.
- **Protocol template.** The App Server's thread/turn/item model, server-initiated approval requests and generated TS/JSON schemas are a proven template for a protocol shared by CLI and desktop.

### Gaps
- macOS Seatbelt and Linux sandbox internals (Landlock, seccomp, bubblewrap) were not verified this session. Only the `linux-sandbox` and `bwrap` directory names were confirmed.
- The exact App Server method names for command-execution and file-change approvals were in the truncated part of the doc.
- Not captured:
  - the latest Codex version number as of Dec 2026;
  - the desktop app's technology (Electron?) and whether it is available on Windows;
  - the token size of Codex's system prompt and tool definitions;
  - whether llama.cpp PR #21174 has been merged.
- Whether each `codex-rs` crate is marked `publish = false` was not checked in the Cargo.toml files.

## 3. Other harnesses: Goose, Qwen Code, pi, Crush, Aider, Cline/Kilo/Roo, OpenHands, mini-swe-agent

### Takeaway
For small local models, the reported winners share three traits:
1. A tiny prompt and few tools: pi (<1k tokens) and Cline's compact prompt (−90%).
2. No dependence on native tool calling: mini-swe-agent's bash-in-text and Goose's tool shim.
3. A plain OpenAI-compatible client.

Licenses are permissive (MIT or Apache-2.0) except Crush (FSL-1.1-MIT, not OSI). Status varies widely:
- Aider is effectively in maintenance.
- Goose moved to the Linux Foundation's AAIF.
- Kilo's CLI is an OpenCode fork.
- Roo Code is reportedly discontinued (unconfirmed).

I found no controlled, cross-harness benchmark of small local models.

### Cited Findings
**Comparison snapshot (Dec 2026)**

| Project | License | Language / runtime | Status | Local-model support | Hooks / permissions |
|---|---|---|---|---|---|
| Goose (aaif-goose/goose) | Apache-2.0 [primary] | Rust core; desktop + CLI; desktop talks to backend over ACP (`goose acp`) [primary] | Active; 57.5k stars; now part of Agentic AI Foundation (Linux Foundation) [primary] | Loads local models in-process "without a separate model server"; experimental tool shim for non-tool-calling models [primary/snippet] | ACP permission requests to clients [primary]; four approval modes per third-party guide [secondary] |
| Qwen Code | Apache-2.0 [secondary] | TypeScript (Gemini CLI fork, adapted from v0.8.2) [secondary] | Active (Alibaba/Qwen) | Any OpenAI-compatible base URL; Ollama/vLLM [secondary] | Inherited from Gemini CLI (not verified) |
| pi (pi-mono, `@mariozechner/pi-coding-agent`) | MIT [primary] | TypeScript/Node | Active (unpkg shows 0.68–0.73.x) [snippet] | `models.json` custom OpenAI-compatible providers [primary] | YOLO by default; `tool_call` extension event (block per 3rd-party guide) [primary/secondary] |
| Crush (charmbracelet/crush) | FSL-1.1-MIT (not OSI) [primary] | Go (not verified this session) | Active | "local models" supported [primary]; Ollama, LM Studio, llama.cpp per guides [secondary] | Hooks documented, reportedly Claude Code-compatible [secondary] |
| Aider | Apache-2.0 [secondary] | Python | Maintenance-like: last feature release v0.86.0 (Aug 2025), patch v0.86.2 (12 Feb 2026) [secondary] | Text edit formats; no tool calling needed (not verified this session) | Git-based undo (not verified) |
| Cline | Apache-2.0 [primary] | TypeScript (VS Code, CLI, SDK, desktop app) | Active; 72.2k stars [primary] | Ollama, LM Studio, any OpenAI-compatible API; compact prompt [primary] | Every edit/command needs approval by default; SDK lifecycle hooks for policy [primary] |
| Kilo Code / Kilo CLI | MIT [secondary] | TypeScript; CLI is an OpenCode fork [primary] | Active; CLI 1.0 Feb 2026 [secondary] | Ollama, LM Studio, OpenAI-compatible [secondary] | OpenCode-style |
| OpenHands | MIT label; `enterprise/` exception [primary/snippet] | Python (software-agent-sdk, Agent Server) + web UI + `electron` dir [primary] | Active; 95.3k stars; agent-canvas 1.53.0 image [primary] | LM Studio, Ollama, vLLM, SGLang docs [primary] | Sandboxed runtime (not verified this session) |
| mini-swe-agent | MIT [primary] | Python, ~100-line agent class [primary] | Active; v2 [primary] | Any model via LiteLLM/OpenRouter/Portkey; no tool-calling interface needed [primary] | None built-in; one `subprocess.run` per action [primary] |

**Goose**
- From the README [primary] — [aaif-goose/goose](https://github.com/aaif-goose/goose):
  - Apache-2.0; 57.5k stars.
  - "goose is part of the Agentic AI Foundation (AAIF) at the Linux Foundation."
  - Built in Rust; agent components ("oi-kit") cover a state machine, operations, tools, model providers and context management.
  - It can "Load local models directly inside goose, without a separate model server."
  - On ACP: "Start it as a subprocess: goose acp … This is also how goose Desktop talks to its backend."
- An AAIF blog says Goose ships built-in local inference powered by llama.cpp, in both the CLI and the desktop app. [snippet] — [AAIF blog](https://aaif.io/blog/running-goose-fully-offline-on-a-dgx-spark)
- **Tool shim** (experimental; `GOOSE_TOOLSHIM=true`) converts text-format tool calls into real tool calls, using a second interpreter model (default mistral-nemo via Ollama, set by `GOOSE_TOOLSHIM_OLLAMA_MODEL`). It targets local models not fine-tuned for structured tool calling. [snippet] — [Goose tool-shim doc](https://raw.githubusercontent.com/aaif-goose/goose/main/documentation/docs/guides/tool-shim.md)
- Permission modes are fully autonomous (default), manual approval, smart approval and chat-only. [secondary] — [bestllmfor.com guide](https://bestllmfor.com/guide/goose-agent-local/)

**Qwen Code**
- A Gemini CLI fork adapted from v0.8.2 and tuned for Qwen3-Coder. It is Apache-2.0 and supports OpenAI-compatible endpoints (`OPENAI_API_KEY` plus base URL) and Ollama/vLLM. [secondary] — [Morph "Qwen Code CLI"](https://www.morphllm.com/qwen-cli), [Pinggy roundup](https://pinggy.io/amp/blog/best_open_source_cli_coding_agents)
- LLxprt Code is another Gemini CLI fork aimed at local models (LM Studio, llama.cpp). [snippet] — same search set; page not opened.

**pi (Mario Zechner)**
- From the author's blog (30 Nov 2025) [primary] — [mariozechner.at](https://mariozechner.at/posts/2025-11-30-pi-coding-agent/):
  - "pi's system prompt and tool definitions together come in below 1000 tokens."
  - Four default tools: `read`, `write`, `edit`, `bash`.
  - Measured MCP descriptions cost 13.7k tokens for Playwright MCP and 18k for Chrome DevTools MCP.
  - "pi runs in full YOLO mode" because "we cannot solve this trifecta of capabilities (read data, execute code, network access)."
- From the README [primary] — [pi README (unpkg)](https://unpkg.com/@mariozechner/pi-coding-agent/README.md):
  - MIT.
  - Built-in tools are `read`, `bash`, `edit`, `write`, `grep`, `find`, `ls`.
  - "No permission popups": the advice is to run in a container or build confirmation flows with extensions.
  - Custom providers go in `~/.pi/agent/models.json`.
  - Modes: interactive, `-p`, `--mode json`, `--mode rpc` (strict LF-delimited JSONL over stdin/stdout), and an SDK (`createAgentSession`).
  - Auto-compaction is "lossy", but full history stays in JSONL (`/tree`).
  - Extension API: `pi.registerTool`, `pi.registerCommand`, `pi.on("tool_call", …)`.
- A `tool_call` handler that returns a block with a reason stops the call, and the model sees the reason. [secondary] — [allthings.how](https://allthings.how/pi-coding-agent-the-minimal-terminal-harness-you-extend-yourself/)

**Crush (Charm)**
- From the README [primary] — [Crush README](https://raw.githubusercontent.com/charmbracelet/crush/main/README.md):
  - License "FSL-1.1-MIT".
  - Supports "local models"; uses LSPs; MCP over `http`, `stdio` and `sse`; config file `crushrc`; hooks documented under Integrations.
- The FSL license forbids competing commercial products or services, and each version converts to MIT after two years. [secondary] — [rywalker.com/research/crush](https://rywalker.com/research/crush), [innFactory](https://innfactory.ai/en/ai-harness/crush/)

**Aider**
- Its last feature release was v0.86.0 (Aug 2025), followed only by patch v0.86.2 (12 Feb 2026). Commits continued until about 22 May 2026. Apache-2.0, ~46–48k stars. [secondary] — [rywalker.com/research/aider](https://rywalker.com/research/aider), [PyPI aider-chat](https://pypi.org/project/aider-chat)

**Cline / Kilo / Roo**
- Cline [primary] — [cline/cline](https://github.com/cline/cline):
  - Apache-2.0 ("Apache 2.0 © 2026 Cline Bot Inc.").
  - "Every file edit and terminal command requires your approval", with optional auto-approve.
  - The SDK can "register tools and lifecycle hooks programmatically" for auditing and policy enforcement.
  - Supports Ollama, LM Studio and any OpenAI-compatible API.
- Cline's LM Studio guide says the compact prompt "reduces the prompt size by 90% while maintaining core functionality." [primary/snippet] — [Cline docs LM Studio](https://docs.cline.bot/running-models-locally/lm-studio)
- Kilo rebuilt its VS Code extension on the same core as Kilo CLI (GA 2 Apr 2026). [secondary, single source] — [Morph comparison](https://www.morphllm.com/comparisons/kilo-code-vs-opencode)
- Kilo and OpenCode are "both MIT". [secondary] — [Morph comparison](https://www.morphllm.com/comparisons/opencode-vs-kilo-code)

**OpenHands**
- The repo shows an "MIT license" label and 95.3k stars.
  - The `software-agent-sdk` is "Python SDK, Agent Server, agents, tools, conversations, workspaces, events, and the canonical server API".
  - The Agent Server is "a REST API for running multiple agents on a single machine".
  - The web UI runs at localhost:8000. [primary] — [OpenHands repo](https://github.com/OpenHands/OpenHands)
- The `enterprise/` directory carries a separate license. [snippet]
- Local LLM docs cover LM Studio, Ollama, vLLM and SGLang, with Devstral as an example. [primary/snippet] — [OpenHands local LLMs](https://docs.openhands.dev/openhands/usage/llms/local-llms)

**mini-swe-agent**
- From the README [primary] — [SWE-agent/mini-swe-agent](https://github.com/SWE-agent/mini-swe-agent):
  - MIT; v2.
  - "Does not have any tools other than bash", and it "doesn't even need to use the tool-calling interface of the LMs".
  - History is linear, and each action runs in its own `subprocess.run`.
  - Claims "Scores >74% on the SWE-bench verified benchmark" (with frontier models).
  - Models connect via LiteLLM, OpenRouter or Portkey.

### Inferences
- **Most local-model-friendly designs, ranked by mechanism:**
  1. **mini-swe-agent:** no tool-calling interface, bash only, and a single execution choke point (`subprocess.run`). That makes it trivial to intercept, but it has no file-edit tool safety.
  2. **pi:** under 1k tokens of prompt, 4 tools, RPC/SDK modes, and an extension `tool_call` gate. MIT makes it the best candidate to fork or borrow ideas from among TypeScript harnesses, though it is Node-based and YOLO by default.
  3. **Goose:** Rust, Apache-2.0, in-process local inference, a tool shim, and ACP. It is a credible Rust base if we accept its architecture.
  4. **Cline:** the compact prompt helps local models, but it is VS Code-centric.
- **Crush** has an FSL license that blocks any competing commercial product for two years per version. Avoid it as a code base and use it for inspiration only.
- **Aider:** its edit-format research is still valuable, but the project's slowed maintenance makes it a poor base.

### Gaps
- I found no benchmark that runs these harnesses side by side with the same small local model. Claims of which works best rest on design properties and anecdotes.
- Not verified this session:
  - Crush's language and runtime (believed to be Go/Bubble Tea) and its exact hook semantics;
  - Goose's desktop technology (Electron?) and its official permission-mode docs;
  - Qwen Code's prompt size and hook support;
  - Aider's local-model guidance.
- Qwen OAuth status conflicts: one secondary source says it was discontinued on 15 Apr 2026, while a mirror changelog says the quota was cut to 100 requests/day on 13 Apr 2026. Verify on QwenLM/qwen-code.
- Roo Code was labelled "discontinued" on one third-party comparison page (checked Oct 2026). Unconfirmed; no primary source found.
- The claim that Anaconda acquired Kilo Code in July 2026 appeared in one third-party comparison only. Unconfirmed.

## 4. What makes small local models effective in agent loops (tool-call format, caching, context, edit formats)

### Takeaway
The evidence is thin and mostly anecdotal, but it points the same way:
- Use llama.cpp's **native** tool-call handlers (`--jinja`, with a template the server recognizes). The Generic fallback is less efficient, and KV-cache quantization hurts tool calling.
- Keep the prompt and tool list **small and byte-stable** so llama-server's prefix cache survives each turn.
- Add **text-fallback parsing and anti-loop rules** to rescue weak models.
- Prefer **search/replace** edits.

Format choice matters less for small models than for large ones.

### Cited Findings
**Tool-calling format (llama.cpp)** [primary] — [llama.cpp function-calling docs](https://github.com/ggml-org/llama.cpp/blob/master/docs/function-calling.md)
- Tool calling needs `llama-server --jinja` and a tool-capable template, which can be checked in `/props` under `chat_template` or `chat_template_tool_use`.
- Native handlers exist for:
  - Llama 3.1/3.2/3.3, Functionary v3.1/v3.2, Hermes 2/3, Qwen 2.5 (incl. Coder), Mistral Nemo, Firefunction v2, Command R7B, GPT-OSS (Harmony), LLM-jp-4.1;
  - DeepSeek R1, flagged as "WIP / seems reluctant to call any tools?".
- Other templates fall back to "Generic", which "may consume more tokens and be less efficient than a model's native format."
- `parallel_tool_calls` is off by default.
- "Beware of extreme KV quantizations (e.g. `-ctk q4_0`), they can substantially degrade the model's tool calling performance."
- Use `--chat-template-file` to override buggy templates.

**Practitioner tests (anecdotal)**
- One test (2026, Ollama, 7 models, one task, one run each) [anecdote] — [dev.to kuroko1t](https://dev.to/kuroko1t/what-happens-when-local-llms-fail-at-tool-calling-testing-7-models-with-a-rust-coding-agent-cep):
  - 4 models passed and 3 failed, and parameter count did not predict success.
  - qwen2.5-coder:14b printed tool-call JSON as text, making zero real calls.
  - qwen2.5:7b asked the user instead of calling `edit_file`.
  - qwen2.5:14b used the wrong `old_text` in an edit and gave up.
  - Mitigations that worked:
    - A prompt rule against repeating a failing call cut qwen3:14b from about 30,000 tokens and 10+ calls to 8,946 tokens and 3 calls.
    - A JSON-in-text fallback parser recovered calls.
    - A "question detector" re-prompt fired in 3 of 5 qwen2.5:7b runs.
- In one multi-step local agent-loop test, all MoE/MatFormer variants failed a heavy workflow while all dense variants passed. [snippet/anecdote] — [dev.to thlandgraf](https://dev.to/thlandgraf/four-failure-modes-youll-hit-running-a-local-llm-in-a-multi-step-agentic-loop-3kd9)
- Clean-data SFT lifted Qwen3-1.7B's in-distribution agent success to 99%. [snippet; preprint] — [arXiv 2610.35981 "Small agents should know what their tools do"](https://arxiv.org/pdf/2610.35981)

**Harness designs that avoid native tool calling**
- mini-swe-agent never uses the tool-calling API (bash in text). [primary] — [mini-swe-agent](https://github.com/SWE-agent/mini-swe-agent)
- Goose's tool shim translates text tool calls using a second local model. [snippet] — [Goose tool shim](https://raw.githubusercontent.com/aaif-goose/goose/main/documentation/docs/guides/tool-shim.md)

**Prompt and tool size**
- pi's prompt plus tools come in under 1,000 tokens, while single MCP servers cost 13.7k–18k tokens of tool descriptions. [primary] — [mariozechner.at](https://mariozechner.at/posts/2025-11-30-pi-coding-agent/)
- Cline's compact prompt cuts about 90% for local inference. [primary/snippet] — [Cline LM Studio docs](https://docs.cline.bot/running-models-locally/lm-studio)
- Ollama says OpenCode needs 64k+ context. [primary] — [Ollama OpenCode page](https://docs.ollama.com/integrations/opencode)
- "By default, Ollama uses a context window of 4096 tokens." [anecdote] — [tkamucheka blog (15 Feb 2026)](https://tkamucheka.github.io/blog/2026/02/15/opencode-ollama-integration)
  - The same author ran qwen3:14b at 40,960 context, using about 16 GB of a 20 GB GPU.
- A llama-server user with `--ctx-size 16384` got HTTP 400 at about 15,953 tokens because the full history was being resent. [snippet] — [continuedev/continue #9797](https://github.com/continuedev/continue/issues/9797)

**Prompt caching / prefix reuse (llama.cpp)**
- llama-server reuses only an unchanged prompt prefix. Anything that rewrites the system prompt, tool definitions or early history each turn defeats the cache. Slot assignment also matters, because a request on a different slot or a discarded slot loses reuse. [secondary] — [Vincent Schmalbach blog](https://www.vincentschmalbach.com/why-llamacpp-reprocesses-the-whole-prompt-after-every-tool-call-and-how-to-keep-the-kv-cache-warm/)
- PR #16391 added `--cache-ram`, a host-RAM prompt cache. Its author says it lets an agent use a single slot "without trashing the prompt cache". [snippet] — [llama.cpp PR #16391](https://github.com/ggml-org/llama.cpp/pull/16391)
- `--cache-reuse N` reuses chunks via KV shifting. It defaults to 0 (off) and requires prompt caching. [snippet] — [llama.cpp discussion #13606 "KV cache reuse with llama-server"](https://github.com/ggml-org/llama.cpp/discussions/13606)
- The server README reportedly warns that prompt caching can make results nondeterministic on some backends. [snippet] — same search set

**Context management**
- pi auto-compacts on overflow or near the limit. Compaction is "lossy", and the full JSONL history is kept. [primary] — [pi README](https://unpkg.com/@mariozechner/pi-coding-agent/README.md)
- Codex has `PreCompact`/`PostCompact` hooks. It moves hook output larger than about 2,500 tokens to disk and inserts a preview instead. [primary] — [Codex hooks](https://learn.chatgpt.com/docs/hooks)
- OpenCode V2 has a `compaction` hook. [primary] — [OpenCode server plugins](https://opencode.ai/docs/build/plugins/server/)

**Edit formats**
- Diff-XYZ (arXiv 2510.12487, NeurIPS 2025) [primary, peer-reviewed venue] — [arXiv 2510.12487](https://arxiv.org/abs/2510.12487):
  - **Search/replace** is the best format for larger models.
  - Smaller open models "benefit little" from any format, and modified udiff variants are sometimes best for them.
  - Search/replace works because each edit stands alone, with no hunk headers or line counts to get right.
  - The paper notes that GPT-4.1 was trained on the V4A `apply_patch` format, a training advantage that non-OpenAI small models lack.
- A newer paper, AiXapply (arXiv 2611.07634), compares search-and-replace with unified diff using specialized small "apply" models. Not read. [snippet] — [arXiv 2611.07634](https://arxiv.org/pdf/2611.07634)

### Inferences
- For 8–32k contexts, the fixed prefix (system prompt plus tool schemas) should stay well under about 2k tokens, pi-style, and byte-identical across turns. Put dynamic data (date, git status, file lists) after the cached prefix or inside tool results. This keeps llama-server's prefix cache effective, which matters a lot on CPU-heavy, 4 GB-VRAM hardware where prompt processing dominates latency.
- A two-path tool layer looks most robust:
  1. native `--jinja` tool calls for models with recognized templates;
  2. text-format tool-call parsing (JSON or XML in text) as a fallback, plus anti-loop and "asked instead of acted" detectors.

  Optional JSON-schema/GBNF-constrained decoding could replace the fallback for weak models; it was not verified this session.
- Prefer a search/replace or exact `old_text`→`new_text` edit tool, with fuzzy-match recovery and clear error messages. Avoid line-number diffs. Do not adopt `apply_patch` for non-OpenAI models just because Codex uses it.

### Gaps
- Not verified this session: llama.cpp's lazy-grammar and JSON-schema-constrained tool-call decoding; the `grammar`/`json_schema` request fields; the native-handler list for Qwen3/Qwen3-Coder and newer families. The fetched docs page did not mention grammars.
- I found no rigorous benchmark comparing native tool calls, text-format calls and constrained decoding on small (≤14B) models in an agent loop. One snippet claimed text-parsed tools beat native calls 25/25 vs 15/25 for a 9B model, but I could not pin its source.
- I found no Terminal-Bench or Aider-leaderboard numbers for small local models in this session.

## 5. Desktop + CLI architecture options (Tauri 2 vs Electron vs Wails, TUI frameworks, shared daemon)

### Takeaway
- **Installer size:** Tauri and Wails ship 10–30× smaller installers than Electron.
- **Windows RAM:** the gap is smaller than the marketing suggests, because WebView2 is Chromium. Measured idle numbers run from about 80 MB (Tauri) vs about 120 MB (Electron) to near parity, and Electron grows faster with more windows.
- **What the major agents converged on:** one local agent service or daemon with a typed protocol, reached by thin clients: OpenCode's HTTP service and SDK, Codex's stdio JSON-RPC App Server, Goose's ACP, pi's JSONL RPC.
- **OpenCode's move to Electron** was driven by WebKit rendering on macOS/Linux and by fragile startup of the sidecar process (including on Windows), not by RAM. A Rust core embedded directly in Tauri avoids both of those problems on Windows.

### Cited Findings
**Measured numbers (all small-N blog tests)**
- Levminer (22 Aug 2022; Windows 11; i5-4570, 16 GB; "not a scientific test"), same app in Tauri vs Electron [anecdote] — [dev.to levminer](https://dev.to/levminer/tauri-vs-electron-real-world-application-eah):
  - Installer about 2.5 MB vs about 85 MB.
  - Idle RAM about 80 MB vs about 120 MB.
  - Startup about 2 s vs about 4 s.
- Hopp (7 Jul 2025; macOS; N=1) [anecdote] — [dev.to gethopp](https://dev.to/gethopp/tauri-vs-electron-performance-bundle-size-and-the-real-trade-offs-1el4):
  - Bundle 8.6 MiB (Tauri) vs 244 MiB (Electron).
  - With 6 windows open, about 172 MB vs about 409 MB; Electron renderers used "roughly double" the memory of WKWebView processes.
  - Build time: Tauri 1:20.94 vs Electron 15.8 s.
- A Tauri GitHub issue notes that Tauri on Edge WebView2 "had similar memory usage with Electron… both are based on Chromium." [snippet] — [tauri #5889](https://github.com/tauri-apps/tauri/issues/5889)
- **Wails:**
  - Its v3 docs claim binaries of about 15 MB and about 10 MB baseline memory (self-reported). [snippet] — [Wails v3 "Why Wails?"](https://v3.wails.io/quick-start/why-wails)
  - A personal gist found about 60 MB (Wails) vs about 57 MB (Tauri) peak runtime memory, and app sizes of 7.4 MB vs 8.3 MB. [anecdote/snippet] — [gist muthuishere](https://gist.github.com/muthuishere/6211bb42946af7c200a9df1b7f8ed773)
  - As of 26 Jun 2026, Wails v2.12.0 is stable and v3 is still alpha. [secondary/snippet] — [digitalapplied 2026 matrix](https://www.digitalapplied.com/blog/desktop-apps-web-stack-tauri-electron-deno-wails-2026)
- OpenCode gave no size or RAM numbers for its own Electron switch and accepted the larger bundle. [primary] — [dev.to brendonovich](https://dev.to/brendonovich/moving-opencode-desktop-to-electron-4hip)

**TUI frameworks**
- **OpenTUI** (Zig core with a C ABI; TypeScript with React or Solid; powers OpenCode; Bun FFI; Bun ≥1.3 or Node). One guide notes that Go and Rust TUI libraries give smaller binaries and slightly better raw performance. [primary/secondary] — [anomalyco/opentui](https://github.com/anomalyco/opentui), [Better Stack](https://betterstack.com/community/guides/scaling-nodejs/opentui-react/)
- **ratatui + crossterm** (Codex): forked for color queries, with a custom diff renderer. One third-party blog says a pre-v0.145 Codex TUI re-rendered the whole conversation on every update until incremental markdown rendering was added (Jul 2026). [secondary] — [Mintlify Codex TUI](https://www.mintlify.com/openai/codex/architecture/tui), [Codex v0.145 rendering write-up](https://codex.danielvaughan.com/2026/07/26/codex-cli-v0145-terminal-rendering-pipeline-incremental-markdown-inline-visualization-performance/)
- **Claude Code** (a React/terminal TUI) had well-known flicker. Anthropic shipped a "differential renderer", and v2.0.72 (Dec 2025) reportedly removed the flicker without using the alternate screen. Users propose DEC mode 2026 synchronized output for tmux flicker. [secondary/snippet] — [steipete.me](https://steipete.me/posts/2025/signature-flicker), [claude-code #37283](https://github.com/anthropics/claude-code/issues/37283)
- OpenCode's Rust "opencode-native" client advertises lower memory and idle CPU than its TypeScript TUI. [primary] — [Releases](https://github.com/anomalyco/opencode/releases)

**Shared daemon / server pattern**
- **OpenCode 2.0:** one local service (localhost by default) shared by TUI, web, desktop and script clients, plus an in-process `@opencode/sdk`. [secondary] — [aiidelist](https://aiidelist.com/blog/opencode-2-0-release-code-mode-background-agents.md)
  - v2.4.6 added a "managed policy to disable remote access". [primary] — [Releases](https://github.com/anomalyco/opencode/releases)
  - `opencode pair` issues short-lived login links. [secondary] — [aiidelist](https://aiidelist.com/blog/opencode-2-0-release-code-mode-background-agents.md)
- **Codex:** each client spawns a pinned App Server binary over stdio. There is also an `app-server-daemon` crate, a WebSocket transport (experimental) and Unix sockets. [primary] — [OpenAI harness post](https://openai.com/index/unlocking-the-codex-harness/), [App Server docs](https://learn.chatgpt.com/docs/app-server), [codex-rs tree](https://github.com/openai/codex/tree/main/codex-rs)
- **Goose:** the desktop talks to its backend via ACP (`goose acp` subprocess). [primary] — [aaif-goose/goose](https://github.com/aaif-goose/goose)
- **pi:** `--mode rpc` speaks strict JSONL over stdin/stdout, plus an embeddable SDK. [primary] — [pi README](https://unpkg.com/@mariozechner/pi-coding-agent/README.md)
- **OpenCode on Tauri:** the sidecar `opencode serve` hurt startup and "occasionally just failed", including on Windows. [primary] — [dev.to brendonovich](https://dev.to/brendonovich/moving-opencode-desktop-to-electron-4hip)

### Inferences
- **Windows-first and lean.** A **Rust core** linked directly into a Tauri 2 desktop (no sidecar), with a **ratatui** CLI and a **stdio/named-pipe JSON-RPC protocol modeled on the Codex App Server**, gives the smallest installer and a single policy choke point. It also lets us vendor Codex's Windows sandbox, execpolicy and apply-patch crates (Apache-2.0).
- **Expected RAM on Windows.** Expect Tauri and WebView2 to save installer size more than RAM (roughly 80 vs 120 MB idle in one test). The real memory budget is the llama.cpp model and its KV cache, not the UI shell.
- **Later macOS/Linux ports.** OpenCode's WebKit complaints mean UI testing on WKWebView and WebKitGTK must be planned; an Electron fallback stays possible if the UI is a plain web app.
- **Daemon design.** One daemon per user, reached by CLI and desktop over a local pipe/socket and not a TCP port, reduces remote-access exposure; OpenCode needed a managed policy to disable remote access. Treat the protocol's approval requests (Codex style) as the UI side of the security layer. Enforcement still sits in the core executor and the OS sandbox.
- **Fork vs build.** Given OpenCode's churn and weight and Codex's Responses-only, GPT-tuned core, the evidence favors **building a lean core and reusing components**:
  - Codex Rust crates for the sandbox, execpolicy and patch code;
  - pi's minimal prompt, tool set and RPC ideas;
  - OpenCode's permission-rule semantics (action/resource/effect, last-match-wins, a shell scanner that handles PowerShell);
  - mini-swe-agent/Goose-style text fallbacks for weak tool callers.

  Forking a whole harness looks worse.

### Gaps
- No rigorous, recent (2026) Windows WebView2 RAM benchmark of Tauri 2 vs Electron vs Wails v3 on the same app was found. Several other blog figures surfaced only in snippets with unpinned URLs: installer 1.05 vs 106.1 MB; idle 80 vs 160 MB; a near-tie of 142 vs 149 MB; production-app installers of 12 vs 201 MB.
- I found no measured RAM numbers for Node-based agent services (OpenCode V2, pi) vs Rust agent cores (Codex, Goose) at idle or during a session.
- Not verified this session: Ink (used by Gemini CLI/Qwen Code, believed) and Bubble Tea (Crush, believed) usage and performance; the pi-tui design; the technology of the Codex desktop app.
