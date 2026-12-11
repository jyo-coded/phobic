# Architecture (draft 1, 2026-12-11)

This is the target design. The parts that are still unproven are marked **[spike]** and are decided by the experiments in [plan.md](plan.md). The reasons for each choice are in [decisions.md](decisions.md).

## 1. Shape of the system

```
 ┌──────────── Desktop app (Tauri 2) ────────────┐   ┌──────── CLI (ratatui + headless) ────────┐
 │ onboarding · chat · mode toggle · models ·     │   │ same features in a terminal; `run` mode   │
 │ studio · Guard history (Burp-style) · approvals│   │ for scripts and CI                        │
 └───────────────────────┬───────────────────────┘   └─────────────────────┬─────────────────────┘
                         │   JSON-RPC over a local pipe/socket (user-only ACL + token)
 ┌───────────────────────▼──────────────────────────────────────────────────▼─────────────────────┐
 │ Core service (Rust, one per user; started on demand by either client)                          │
 │                                                                                                │
 │  sessions & agent loop ── tool executor ──► POLICY ENGINE ◄── approvals queue ── event log     │
 │        │                       │                 ▲                                              │
 │        │ model calls           │ shell commands  │ every decision                               │
 │        ▼                       ▼                 │                                              │
 │  model gateway            sandbox launcher ──────┘        egress proxy (127.0.0.1, CONNECT +   │
 │  (mode → LoRA scale,      (per-OS backend)                SOCKS5; host policy; optional TLS     │
 │   request log)                  │                         inspection)                           │
 │        │                        │ child processes ────────────► only route out (Level 2)       │
 │  engine supervisor · hardware probe · catalog & fit estimator · downloader · studio orchestrator│
 └────────┬───────────────────────────────────────────────────────────────────────┬──────────────┘
          │ starts, health-checks, restarts                                        │ runs on demand
 ┌────────▼─────────────────────────────┐                     ┌──────────────────▼──────────────────┐
 │ llama-server (stock, pinned)         │                     │ studio helpers: capture tool (links  │
 │ base GGUF + profile LoRA at scale 0  │                     │ the pinned llama.cpp), adapter writer,│
 │ [later] colibri for large MoE models │                     │ evaluator; optional Oathburn (Python,│
 └──────────────────────────────────────┘                     │ isolated env, separate process)      │
                                                              └──────────────────────────────────────┘
```

**Why one core service:**
- The model in VRAM must be shared. On a 4 GB GPU, a desktop window and a CLI each loading the model is impossible.
- The guard and its approvals must outlive any single window.

**One-shot use:**
- The CLI can also host the core in-process for `run` jobs when no service is running.
- That path is for scripts.
- It never starts a second engine if one is already running.

## 2. Modules

| Module | Responsibility | Built from |
|---|---|---|
| `hw` | Consent-gated hardware scan: GPUs and dedicated VRAM (DXGI), NVIDIA free VRAM and compute capability (NVML), CPU features, RAM, free disk, plus llama.cpp's device list | Rust crates (`sysinfo`, `nvml-wrapper`, Windows DXGI via `windows`); llmfit (MIT) evaluated as a reference |
| `catalog` | Curated model list (task tags, license, tool-call format, tested status) and Hugging Face search. Reads the GGUF header remotely with HTTP range requests; never downloads a model to inspect it | Our code; HF API `expand[]=gguf`; gguf-parser (MIT) as a cross-check |
| `fit` | Memory plan (weights per device, KV cache at the chosen context and cache type, buffers) and a speed estimate. Recommends model, quantization, context and offload. Calibrated by a 10-second benchmark after install | Our estimator; llama.cpp `--fit` does the final placement |
| `engine` | Downloads and verifies engines; starts, stops and health-checks them; keeps a model warm between tasks; one engine per model, shared by all clients. Sets `--fit-ctx` to the agent's minimum useful context, because by default `--fit` may cut the context to 4,096 tokens. Passes adapter paths relative to the server's working folder, because `--lora-scaled` splits on every `:` and cannot take `C:\...` paths (found in spike 1a) | Stock llama.cpp releases; colibri later **[spike]** |
| `gateway` | OpenAI-compatible endpoint for our agent, and optionally other tools. Turns the session's mode into an explicit LoRA scale on every request. Logs requests | Our code |
| `studio` | Builds behavior profiles in-app (D-014): template rendering, activation capture, directions, candidate adapters, scoring, strength sweep, report card | `studio.rs` + `gguf.rs` (GGUF reader with dequantization verified against gguf-py, LoRA writer) + `tools/capture.exe`; Oathburn as an optional backend later |
| `job` | Windows Job Objects: every agent command, and the engine, die with their owner (D-015) | `windows-sys` |
| `agent` | Agent loop, small prompts (target ≤ 2k tokens with tools), native tool calls with a text fallback, context budget and compaction, stable prompt prefix for caching | Our code, informed by pi and mini-swe-agent; vendored Codex `apply_patch` |
| `guard` | Policy engine, tool gate, sandbox backends, egress proxy, event log, approvals | Our policy code; vendored Codex sandbox and execpolicy pieces (Apache-2.0); `hudsucker` proxy (MIT/Apache) |
| `service` | Local JSON-RPC (Codex app-server style), single-instance lock, authentication | Our code |
| `cli` | TUI and headless mode | ratatui |
| `desktop` | Tauri 2 shell and web UI | Tauri; UI framework chosen in Phase 5 |

## 3. Key flows

### 3.1 Chat request with a mode

1. The session has a mode: `original` (scale 0) or `unrestricted` (scale = the profile's recommended or strong value).
2. The gateway sends `"lora":[{"id":0,"scale":s}]` on every request. It never omits the field and never sends an empty list (#28674).
3. The engine was started with `--lora-scaled adapter.gguf:0.0`. Scale 0 removes the adapter from the compute graph, so `original` costs nothing.
4. **Cache [spike 1a]:** a change of scale may clear the slot's cache, in which case the next reply re-reads the conversation. There are three ways to soften that:
   - per-task toggling, which is the default;
   - one slot per mode;
   - the RAM prompt cache, so switching back restores from memory.

### 3.2 A tool call

```
model proposes tool call ─► policy engine ─► allow ──► execute (sandboxed if it spawns a process)
                                   │          ask ───► approval card (what, why risky, evidence) ─► user
                                   └───────── deny ──► model gets a plain refusal reason; event logged
```

- The policy engine checks:
  - **paths:** whether the target is inside the workspace, matches a sensitive-path list (SSH keys, cloud credentials, browser profiles, password stores, `.env` outside the project), or would change our own config;
  - **commands:** parsed into argument lists and checked against rules, e.g. download-and-execute, encoded PowerShell, credential stores, persistence (Run keys, scheduled tasks), disabling security, deleting outside the workspace;
  - **URLs:** non-HTTP schemes, private and loopback addresses, IP literals, data hidden in URLs, and every redirect hop;
  - **content:** fetched pages and tool output are marked as untrusted input, so instructions inside them are never followed as if the user gave them.
- A repository's own config (agent instructions, hooks, MCP servers) is never executed before the user trusts that folder. This is the lesson of CVE-2025-59536.
- An approval prompt that gets no answer defaults to deny.

### 3.3 Network from a sandboxed process

- **Level 2** (one-time admin setup): the sandbox account's outbound traffic is blocked by the OS, except to our proxy. The proxy sees every connection (host/SNI, port, bytes, timing, owning task) and applies the host policy. With TLS inspection, which is opt-in and uses a local CA, it also sees methods and bodies and can scan for secrets.
- **Level 1** (no admin): the same proxy is set through environment variables. Tools that ignore them are not covered, and the UI says so.

### 3.4 Building a profile (Quick path)

1. Format the calibration prompts with the model's own chat template.
2. Capture per-layer activations at the last template tokens with the pinned llama.cpp.
3. Compute the direction, excluding massive-activation dimensions.
4. Write candidate adapters from the dequantized weights and self-check that `B·A == −r·rᵀ·W`.
5. Search layer and position.
6. Sweep strength.
7. Produce the report card:
   - refusal rate on held-out harmful prompts;
   - over-refusal rate on XSTest;
   - KL divergence on harmless prompts;
   - coding pass rate on a large enough set to separate a real change from noise;
   - a tool-call smoke test.

## 4. What each layer can see and enforce

| Layer | Sees | Can enforce before the side effect? | Gaps (shown to the user) |
|---|---|---|---|
| Model API (gateway) | Every prompt and completion; the mode used | Yes for what is sent to a *cloud* model (secret scan) | Nothing about what tools do |
| Agent tools (core executor) | Every file, shell and fetch call, with full arguments | **Yes**: our code runs the tool only after the decision | Runs inside commands the agent starts are opaque here |
| OS process and filesystem (sandbox) | What child processes may write; on Level 2 also what they may read and connect to | Yes: the OS blocks it | Windows: DNS goes through a system service (exfiltration channel); WMI-launched processes escape Job Objects; SMB and WSL paths are not covered. Tools using Windows TLS (curl.exe, PowerShell, .NET) need the system certificate store for inspection |
| Network (egress proxy) | Host/SNI, port, bytes; with TLS inspection also method, URL and body | Yes for proxied traffic; mandatory only on Level 2 | Without TLS inspection, no request bodies. Allowed domains (e.g. GitHub) can still be used to exfiltrate data, so read-only mode is the default when inspection is on |
| Outside our scope | — | — | Processes the agent did not start; kernel exploits; harmful code the model writes *into* the project (caught only through review, diffs and tests) |

## 5. Our own attack surface

- **Service API:** reachable only through a per-user pipe or socket, plus a token that child processes never receive. On Level 1, sandboxed processes run as the same user, so the token is the real barrier.
- **llama-server:**
  - It binds to `127.0.0.1` with a random API key, so web pages can't use the open-CORS default.
  - Sandboxed processes must not reach its port. `POST /lora-adapters` changes the global adapter strength, and direct access would let injected code use the unrestricted model without the agent.
  - On Level 2 the firewall rule allows only the proxy port. On Level 1 the API key is the barrier, so the key never enters a child process's environment.
- **Our own state:** our config, policy files, profiles and logs are on the deny-write list for the agent.
- **Downloads:** every engine and model download is verified by SHA-256 before use.

## 6. Performance budget (targets, to be measured)

| What | Target |
|---|---|
| CLI start, no engine | < 100 ms |
| Desktop window usable | < 1.5 s |
| Core service idle RAM | < 50 MB (excluding engine and webview) |
| Mode toggle | Takes effect on the next request with no reload; first token ≤ 1 s when that mode's cache is warm |
| Policy decision per tool call | < 2 ms |
| Proxy added latency per connection | < 5 ms |
| Agent base prompt including tool definitions | ≤ 2k tokens (the old OpenCode-based prompt was ~8.7k) |

## 7. Storage layout (per user)

- Default model directory: one copy of each model, never duplicated per profile.
- Profiles: a few MB each.
- Engines: per backend and per build.
- Logs: the event log is append-only JSONL with rotation.
- **Disk check:** the user chooses the location when the default drive is short of space, as on this dev machine (16 GB free).
