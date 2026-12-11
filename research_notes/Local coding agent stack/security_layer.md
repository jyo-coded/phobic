# Security layer for a local coding agent: sandboxing, egress control and agent-specific threats (state as of 11 Dec 2026)

Scope note: this covers the "Burp Suite-like" policy/proxy layer for a local coding agent that runs models with reduced refusals (Windows-first, later macOS/Linux). Each finding carries its source and, where it matters, a date. Statements under "Inferences" are my reasoning, not sourced facts. Anything I could not verify in this session is under "Gaps".

---

## 1. Anthropic sandbox-runtime ("srt"): license, mechanism, Windows status, maturity

### Takeaway
srt is Apache-2.0 and is labeled a "Beta Research Preview" (v0.0.7x–0.0.8x range in Dec 2026). On Linux it uses bubblewrap with the network namespace removed, so all egress has to pass through host-side HTTP and SOCKS5 proxies. On macOS it uses Seatbelt with a localhost-only rule. It now also has a **native Windows alpha**: a dedicated `srt-sandbox` local account, a write-restricted token, ACLs, and a WFP egress filter keyed on the account SID. The Windows alpha needs a one-time UAC-elevated install and has significant documented bypasses: DNS through Dnscache, token impersonation, SMB/WSL, and broken Schannel clients. Claude Code's own docs still say Claude Code runs unsandboxed on native Windows and that you should use WSL2.

### Cited Findings
**License, status, packaging**
- License is Apache-2.0. The README opens with a "Beta Research Preview" notice: "APIs and configuration formats may evolve." Version references in the README run v0.0.76 → v0.0.77 → "first release after 0.0.79". The repo showed about 7.5k stars and 191 open issues when read in Dec 2026. Install is `npm install -g @anthropic-ai/sandbox-runtime`, and it works as a CLI (`srt`) or a library (`SandboxManager`). — [sandbox-runtime README](https://github.com/anthropic-experimental/sandbox-runtime)
- The design philosophy is "secure-by-default… processes start with minimal access, and you explicitly poke only the holes you need". The README also says "Both filesystem and network isolation are required for effective sandboxing." — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)

**Linux mechanism**
- srt runs bubblewrap with the network namespace removed. "All network traffic must go through the proxies running on the host (listening on Unix sockets that are bind-mounted into the sandbox)", and socat relays the traffic. Unix-socket blocking uses seccomp BPF on x64/arm64 only. Dependencies are bubblewrap ≥0.4.0 (0.5.0+ recommended; CI tests 0.12.0), socat and ripgrep. On Ubuntu 24.04+, `kernel.apparmor_restrict_unprivileged_userns` may need to be set to 0. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Linux write rules take literal paths. `denyRead`/`allowRead` globs are expanded once at wrap time. A pattern with a wildcard in its first component is skipped, and "a skipped pattern hides nothing". `SandboxManager.getLinuxGlobPatternWarnings()` reports such patterns. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Sandboxed commands cannot create nested user namespaces (seccomp). Turning on `allowNestedUserNamespaces` means "treat `denyWrite` and the mandatory denies as not holding". `enableWeakerNestedSandbox` (meant for Docker) "considerably weakens security". — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)

**macOS mechanism**
- srt runs `sandbox-exec` with dynamically generated Seatbelt profiles. The profile "allows communication only to a specific localhost port" where the proxies listen. Violations come from the system sandbox log store in real time. Caveats: `enableWeakerNetworkIsolation` "opens a potential data exfiltration vector through the trustd service", and `allowAppleEvents` "removes code-execution isolation". — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)

**Windows (native alpha, not WSL)**
- The sandboxed process runs as a dedicated local user, `srt-sandbox`. srt applies "a Windows Filtering Platform (WFP) egress fence keyed on the account's SID", a write-restricted token, and explicit inheriting ACEs on the working tree. Setup is a one-time elevated step, `npx @anthropic-ai/sandbox-runtime windows-install`, which is idempotent and prompts for UAC once. A bundled `srt-win.exe` ships for x64 and arm64. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Proxy environment variables are advisory on Windows: "the WFP filter is the boundary — a process that ignores or unsets them is still fenced." srt sets `NODE_USE_ENV_PROXY=1` for Node. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Two backends exist: `windows.backend: 'srt-win'` (default) or `'mxc'` (Microsoft Execution Containers). "Nothing falls back from one backend to the other." The MXC backend does not support `network.tlsTerminate`. Under MXC, "MSYS2 programs do not start" (Git Bash `bash.exe`/`sh.exe`), while cmd, PowerShell, native git.exe and node work. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Schannel limitation: tools that use the OS TLS stack (`curl.exe`, PowerShell `Invoke-WebRequest`, .NET `HttpClient`, `winget`, cargo's bundled libcurl) "cannot complete HTTPS handshakes inside the sandbox… There is no workaround for these inside the sandbox." — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Profile read grant: `srt-sandbox` cannot read your profile by default. An optional grant exposes per-user tool installs (`.cargo`, `.nuget`, `.npmrc`, `.gitconfig`…). Once granted, "any sandboxed session on the machine can read those directories… until the grant is removed". The sandbox account exists once per machine, so on shared machines you should install with `--skip-profile-grant`. The first grant "sets an entry on every file under the granted directories… expect minutes on a large profile". — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- The grant always excludes these paths: `.ssh`, `.gnupg`, `.aws`, `.kube`, `.docker`, `.claude`, `.config\gh`, browser `User Data` directories, password-manager stores, Windows credential stores (`Credentials`, `Protect`, `Vault`), and `%LOCALAPPDATA%\Packages`. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Documented Windows limitations, paraphrased closely:
  - Anonymous-token bypass: "A sandboxed thread that impersonates it and then creates its socket can connect directly, without the proxies." The README's own summary: "Treat the network filter as stopping commands that connect directly, not code written to defeat it."
  - A derived restricted token with a deny-only SID "is not fenced at all".
  - DNS: "`getaddrinfo()` is serviced by the `Dnscache` service… so name resolution succeeds even though the subsequent `connect()`… is blocked."
  - SMB/WSL: a sandboxed command "has been observed to read and write a share on this machine's own SMB server… Do not rely on `network.allowedDomains` / `deniedDomains` to cover SMB shares or WSL."
  - The fence does not follow "traffic a system service carries on its behalf".
  - `proxyAuthToken` on the command line is readable by any local principal with `PROCESS_QUERY_LIMITED_INFORMATION`.
  - Per-user installs (nvm/fnm Node, Scoop, `pip install --user`) are unreadable without the profile grant.
  - Another user running `srt-win exec` without `--write-restricted-token` can write into your kept project folders.

  — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)

**Filesystem semantics (all platforms)**
- Reads are allowed everywhere by default, and `allowRead` takes precedence over `denyRead`. Writes are denied everywhere by default ("An empty allow list means no write access"), and `denyWrite` overrides `allowWrite`. A few paths are always writable: the child's stdio, `/tmp/claude`, `~/.npm/_logs` and `~/.claude/debug`. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Mandatory write-denies on Linux/macOS, even inside `allowWrite`: `.bashrc`, `.bash_profile`, `.zshrc`, `.zprofile`, `.profile`, `.gitconfig`, `.gitmodules`, `.ripgreprc`, `.mcp.json`, `.vscode/`, `.idea/`, `.claude/commands/`, `.claude/agents/`, `.git/hooks/` and `.git/config`. `.claude/settings*` is not on this list. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)

**Network/proxy semantics**
- By default all network access is denied. HTTP/HTTPS goes through an HTTP proxy and other TCP through a SOCKS5 proxy. Evaluation order is: `deniedDomains` → `allowedDomains` → `strictAllowlist` deny → per-command list for the presented id → ask callback (if none, deny). — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Allowed hostnames are resolved, and any address in the denied set is dropped: loopback, link-local, multicast, broadcast, cloud metadata endpoints, and the host's own interfaces. `deniedResolvedAddresses` adds ranges such as RFC1918. This check is not applied through `parentProxy`/`mitmProxy`. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Per-command network ids "must be unguessable: at least 128 bits of randomness". They are attribution, "not a boundary between concurrent commands of one session". The ask callback returns `true` to allow, and since the post-0.0.79 change any other truthy value denies. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- `tlsTerminate` (experimental): when the first bytes are a TLS ClientHello, srt terminates TLS inside the SRT process and mints a leaf certificate for the SNI. "The decrypted traffic, and the credentials injected into it, stay inside the SRT process and leave it only re-encrypted". Defaults are `maxTunnels` 256 (over the cap, CONNECT gets 503) and `handshakeTimeoutMs` 10 s. Non-TLS CONNECTs are tunnelled opaquely, or refused with `refuseOpaqueTunnels`. It needs Node, or Bun ≥1.4. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- The CA bundle reaches child tools through `NODE_EXTRA_CA_CERTS`, `SSL_CERT_FILE`, `CURL_CA_BUNDLE`, `GIT_SSL_CAINFO`, `CARGO_HTTP_CAINFO` "etc.", and the bundle path is added to `allowRead`. srt sets `GIT_SSH_COMMAND` so that ssh goes through the CONNECT proxy ("`github.com` admits port 22, `github.com:443` does not"). — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Other features: credential handling (`credentials.envVars` / `files` with `mode: "deny"` or `"mask"`; header masking requires tlsTerminate), `filterRequest` options (`refuseOpaqueTunnels`, `requireHostMatch`, `ambiguousRequestTarget`), `srt proxy` (a standalone HTTP proxy with an external decider), and `--control-fd` (live config updates over a pipe). — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Stated limitations: the network filter "does not otherwise inspect the traffic passing through the proxy". "Allowing `github.com` lets a process push to any repository." "In some cases it may be possible to bypass the network filtering through domain fronting." On Linux the proxy env vars "may be ignored by programs that don't respect these variables". Writes to `$PATH` directories or shell rc files "can lead to code execution in different security contexts". A copy of srt in `<project>/node_modules/` inside a writable project "can be rewritten by a sandboxed command". — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Violation monitoring: macOS Seatbelt log lines, Linux seccomp events and proxy denials go into a `SandboxViolationStore`, keyed by command or `commandId`. Lines are sanitized and truncated to 500 characters, and the `<sandbox_violations>` block is "intended for model consumption". — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)

**How Claude Code uses it (Dec 2026)**
- Claude Code's Bash sandbox is built on srt and covers **shell commands only**: "Claude's file tools, MCP servers, and command hooks run outside it." macOS uses Seatbelt, and Linux/WSL2 use bubblewrap + socat. "On native Windows, Claude Code runs commands unsandboxed. To use the sandbox on a Windows machine, run Claude Code inside a WSL2 distribution." WSL1 is unsupported. The sandbox is off by default. When the platform is unsupported, Claude Code runs commands unsandboxed unless `failIfUnavailable` is true. — [Claude Code sandboxing docs](https://code.claude.com/docs/en/sandboxing)
- Microsoft lists Anthropic Claude Code among MXC integrations that are "coming", not yet shipped, as of 7 Oct 2026. — [Windows Developer Blog, MXC GA](https://blogs.windows.com/windowsdeveloper/2026/10/07/microsoft-execution-containers-policy-driven-containment-for-ai-agents/)

### Inferences
- srt is the most complete open-source (Apache-2.0) component for "OS sandbox plus mandatory proxy" on macOS and Linux. Its Windows path is alpha and, by its own description, stops naive direct connections, not adversarial code. A platform that runs reduced-refusal models should treat srt-win's network fence as a guardrail, not a boundary, until token impersonation and DNS are addressed.
- Because Dnscache resolves names for the sandboxed process, **DNS-based exfiltration still works under srt-win**: data can be encoded in subdomain labels even though `connect()` is blocked. This needs a separate control, for example a WFP rule on the DNS client path or an ETW/Sysmon DNS-query monitor. Neither is provided.
- Breaking Schannel clients inside the sandbox has practical consequences on Windows. Many Windows-native tools will fail, or need routing outside the sandbox, which creates pressure to add escape hatches.
- srt is a library with an ask callback, a violation store and a standalone proxy mode. It can serve directly as the enforcement core under a custom Burp-style UI on macOS and Linux.

### Gaps
- I could not see the Windows install/architecture text in full (the README is about 184k characters). The exact WFP layers and filters, whether `srt-win.exe` source is in the repo, and its license (assumed Apache-2.0 with the repo) are unverified.
- I found no published latency or overhead numbers for srt (wrap time, proxy overhead) on any OS.
- I did not verify which Claude Code version, if any, will switch native Windows to srt-win or MXC. The docs still said "unsupported" in Dec 2026.

---

## 2. OpenAI Codex sandboxing (Linux / macOS / Windows), network proxy, license and reuse

### Takeaway
Codex (Apache-2.0, Rust) enforces its sandbox on spawned commands, not only on built-in tools. It uses Seatbelt on macOS. On Linux it uses bubblewrap as of Dec 2026, and earlier write-ups describe Landlock + seccomp. On Windows it uses a custom native design. The Windows sandbox has two modes. The **unelevated** mode uses a write-restricted token with a synthetic `sandbox-write` SID and ACLs, and its network blocking is only advisory. The recommended **elevated** mode runs commands as dedicated local users (`CodexSandboxOffline` / `CodexSandboxOnline`) with Windows Firewall rules that block all outbound traffic for the offline user. Admin is needed at setup only. OpenAI explicitly rejected AppContainer, Windows Sandbox and integrity-level relabeling. Codex also ships `codex-network-proxy`, an allowlist proxy with HTTP and SOCKS5, optional MITM, a GET/HEAD/OPTIONS-only "limited" mode, and credential substitution. Codex reportedly also supports MXC.

### Cited Findings
**General**
- The repo license is Apache-2.0, per the sidebar and the README line "This repository is licensed under the Apache-2.0 License". The repo had about 138k stars in Dec 2026. — [openai/codex](https://github.com/openai/codex)
- "The sandbox applies to spawned commands, not just to built-in file operations." Git, package managers and test runners inherit the same boundaries. "Codex uses platform-native enforcement on each OS." — [Codex sandboxing docs (learn.chatgpt.com)](https://learn.chatgpt.com/docs/sandboxing)
- Sandbox modes are `read-only`, `workspace-write` (the default for local work) and `danger-full-access`, which "removes the filesystem and network boundaries". Approval policies are `on-request` and `never`. `untrusted` is retired: "Codex and ChatGPT Work no longer support `untrusted`". `approvals_reviewer` is `user` (default) or `auto_review`, and "Automatic review… doesn't change the sandbox boundary." — [Codex sandboxing docs](https://learn.chatgpt.com/docs/sandboxing)
- For managed fleets, "MDM and legacy managed-device requirements take precedence over Agent Security", which in turn takes precedence over the device's requirements file. — [Codex sandboxing docs](https://learn.chatgpt.com/docs/sandboxing)

**macOS / Linux**
- macOS uses built-in Seatbelt with no setup. Linux requires `bubblewrap`: "Codex uses the first `bwrap` executable it finds on `PATH`". Without it, Codex falls back to a bundled helper that "requires support for unprivileged user namespace creation". Ubuntu 24.04 may need the `bwrap-userns-restrict` AppArmor profile. WSL2 uses the Linux implementation. — [Codex sandboxing docs](https://learn.chatgpt.com/docs/sandboxing)
- An earlier description, dated June 2026, has Codex CLI sandboxing with "Seatbelt on macOS and Landlock plus seccomp on Linux". — [Origin HQ MXC internals (4 Jun 2026)](https://www.originhq.com/research/mxc-execution-containers-internals). Treat Landlock+seccomp as the earlier design and bubblewrap as current, per the Dec 2026 docs.

**Windows (primary source: OpenAI engineering post, 13 May 2026)**
- Codex for Windows had no sandbox in Sept 2025. Users had to approve nearly every command or use Full Access. — [OpenAI: Building a safe, effective sandbox to enable Codex on Windows](https://openai.com/index/building-codex-windows-sandbox/)
- Rejected alternatives:
  - AppContainer: a real OS boundary, but it suits narrowly scoped apps, not open-ended shells, Git, Python and build tools.
  - Windows Sandbox: needs a separate desktop and host/guest bridging, and "Windows Sandbox isn't even available on Windows Home SKUs".
  - MIC low-integrity relabeling: too broad, because any low-integrity process could then write the workspace.

  — [OpenAI post](https://openai.com/index/building-codex-windows-sandbox/)
- Unelevated design:
  - A synthetic SID `sandbox-write` gets write, execute and delete ACLs on the cwd and `writable_roots`, with explicit write-deny on `<cwd>/.git`, `<cwd>/.codex` and `<cwd>/.agents`. Commands run under a write-restricted token.
  - Network blocking is advisory only. Proxy variables point at a dead endpoint (`127.0.0.1:9`), `GIT_SSH_COMMAND` is set to fail, and stub ssh/scp sit in a `denybin` directory first on PATH. "Any program that ignores these settings can bypass them". "Network protection is weak."
  - ACL application "can be expensive" and leaves ACL changes on the host.

  — [OpenAI post](https://openai.com/index/building-codex-windows-sandbox/)
- Elevated design (current):
  - Admin is needed at setup only. Setup creates the synthetic SID and two local users, `CodexSandboxOffline` (targeted by firewall rules) and `CodexSandboxOnline` (not targeted). User credentials are stored DPAPI-encrypted where the sandbox users cannot read them. Firewall rules block all outbound traffic for `CodexSandboxOffline`.
  - "Windows cannot match firewall rules to a restricted token's SID". Program-path rules are too coarse, so commands run as a separate principal.
  - Setup asynchronously adds read ACLs for the sandbox users to `C:\Users\<real-user>`, `C:\Windows\`, `C:\Program Files\` and `C:\ProgramData\` (best-effort).
  - `CreateProcessAsUserW` hit a privilege barrier, so `codex.exe` launches `codex-command-runner.exe` as the sandbox user via `CreateProcessWithLogonW`. The runner builds the restricted token and spawns the child. The binaries are `codex.exe`, `codex-windows-sandbox-setup.exe` and `codex-command-runner.exe`.

  — [OpenAI post](https://openai.com/index/building-codex-windows-sandbox/)
- Not covered by OpenAI's post: read/secret protection (Codex can read files "almost anywhere" by default), WFP (not mentioned), and performance numbers. — [OpenAI post](https://openai.com/index/building-codex-windows-sandbox/)
- Code lives in `codex-rs/windows-sandbox-rs` (Cargo.toml, `build.rs`, `codex-windows-sandbox-setup.manifest`, `sandbox_smoketests.py`, `src/`, `tests/`), inside the Apache-2.0 repo. — [openai/codex windows-sandbox-rs directory](https://github.com/openai/codex/tree/main/codex-rs/windows-sandbox-rs)
- Third-party write-ups describe a `[windows] sandbox = "elevated" | "unelevated"` setting in `config.toml`, with elevated recommended. One reports `CreateRestrictedToken failed: 87` in unelevated mode, fixed by switching to elevated. — [Daniel Vaughan blog (May 2026)](https://codex.danielvaughan.com/2026/05/14/codex-cli-windows-sandbox-engineering-restricted-tokens-acls-elevated-architecture/); [continuumcode guide](https://continuumcode.ai/guides/codex-cli-windows/). One source suggests elevated is off by default, which conflicts with the others: [xueai slides](https://xueai.miyang.cn/slides/codex-16.en.html).
- Microsoft lists OpenAI Codex as "already supporting MXC" (7 Oct 2026). — [Windows Developer Blog](https://blogs.windows.com/windowsdeveloper/2026/10/07/microsoft-execution-containers-policy-driven-containment-for-ai-agents/). The Codex proxy README separately says `allow_local_binding` "defaults to true for MXC… MXC rejects an effective false". — [codex-network-proxy README](https://github.com/openai/codex/blob/main/codex-rs/network-proxy/README.md)

**codex-network-proxy**
- "Codex's local network policy enforcement proxy". HTTP listens on `127.0.0.1:3128` and SOCKS5 on `127.0.0.1:8081` (SOCKS5 UDP is a separate setting). On Windows it prefers ports 3128–3159 and 8081–8112 and falls back to ephemeral loopback ports. HTTPS tunnelling uses rustls. — [README](https://github.com/openai/codex/blob/main/codex-rs/network-proxy/README.md)
- Matching semantics:
  - It is allowlist-first: with no `allow` entry, everything is blocked. Deny wins. `*.example.com` matches subdomains only, and `**.example.com` matches the apex plus subdomains. Global `*` is rejected by default. Matching does no IDNA conversion, so Punycode must be used.
  - Hostnames that resolve to private IPs stay blocked even if allowlisted (a best-effort DNS check).
  - A policy hook can override allowlist misses only, never explicit denies.

  — [README](https://github.com/openai/codex/blob/main/codex-rs/network-proxy/README.md)
- MITM and modes:
  - MITM turns on automatically in `limited` mode or when MITM hooks are configured. The CA private key stays in proxy memory, and spawned commands get CA-bundle env vars pointing to immutable public files under `$CODEX_HOME/proxy/`.
  - `limited` mode allows only `GET`, `HEAD` and `OPTIONS`.
  - Hooks match on host, method and path prefix, and can strip headers.
  - Credential handling: native AWS SigV4 re-signing, header placeholder substitution and body substitution (8 MiB default, 16 MiB maximum).
  - Blocked requests get a 403 with `x-proxy-error: blocked-by-allowlist|denylist|method-policy|policy`.

  — [README](https://github.com/openai/codex/blob/main/codex-rs/network-proxy/README.md)
- Enforcement relies on clients honouring `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`. Clients that always bypass the proxy for loopback (e.g. Go `net/http`) "remain blocked by the operating-system sandbox when local binding is disabled". On DNS rebinding, the README says it is hard to prevent without pinning IPs, and advises enforcing egress at a lower layer if hostile DNS is in scope. Policy decisions emit `codex.network_proxy.policy_decision` OTel events, and "Full URLs, paths, and queries are intentionally not logged." — [README](https://github.com/openai/codex/blob/main/codex-rs/network-proxy/README.md)

### Inferences
- The Codex elevated Windows design and the srt-win design converge on the same pattern: a dedicated local user, a restricted/write-restricted token, ACLs, and an egress block keyed on that user (a firewall rule for Codex, WFP for srt). This is strong evidence that **"separate principal + per-SID egress block + one-time admin setup" is the current practical Windows recipe for a non-VM sandbox**.
- The elevated design's offline user is blocked entirely by firewall rule. It is not clear how Codex combines that with its allowlisting proxy for network-enabled commands on Windows (the `CodexSandboxOnline` principal is "not targeted"). If the online user has unrestricted egress, proxy enforcement for it reverts to cooperative env vars.
- The crate is Apache-2.0 and can legally be vendored. Practically it is tied to Codex's three-binary architecture (setup helper, command runner, DPAPI credential storage), so reusing it means adopting that whole architecture, not linking a small library.
- Like srt-win, Codex's per-user firewall approach probably does not stop DNS lookups served by the Dnscache service, since the firewall rule targets the sandbox user's sockets. This is unverified for Codex; srt documents the issue for its own design.

### Gaps
- I could not read the `windows-sandbox-rs` source files (modules, WFP vs. Firewall COM usage, how the online user is constrained) or a crate-level README.
- There is no official Codex Windows sandbox doc page in my fetched set (the learn.chatgpt.com Windows sandbox page was not fetched). Default mode, the exact config key, and MXC-mode selection are unverified beyond third-party blogs.
- I found no published overhead numbers for Codex sandbox setup or runtime.

---

## 3. Windows-native isolation options for child processes: what exists, admin rights, overhead, libraries

### Takeaway
Windows has no single built-in primitive equal to bubblewrap or Seatbelt for open-ended developer tools. Current practical options, as of Dec 2026:
1. A dedicated user + restricted token + ACLs + per-SID firewall/WFP egress block (Codex, srt-win). Admin is needed at setup only.
2. AppContainer/LPAC process containers. Microsoft's **MXC** SDK made these GA on 7 Oct 2026, and Codex and GitHub Copilot already integrate them.
3. VM-class isolation: Windows Sandbox (not on Home), WSL2 with Hyper-V firewall, MXC MicroVM (experimental), or Windows 365.

Job Objects handle process-tree lifetime and limits but not security. WFP filter changes need Administrators or Network Configuration Operators. ETW and Sysmon give observation, not enforcement: they need admin or Performance Log Users and arrive with seconds of lag.

### Cited Findings
**Microsoft Execution Containers (MXC), the most significant 2026 change**
- MXC was announced "generally available" on 7 Oct 2026, with Windows 365 support also GA. Intune management of MXC process containers "will soon be available", and Entra agent identity and Agent 365 controls for local agents are "coming soon". — [Windows Developer Blog (7 Oct 2026)](https://blogs.windows.com/windowsdeveloper/2026/10/07/microsoft-execution-containers-policy-driven-containment-for-ai-agents/)
- Backends:
  - **Process container** (Windows 11, macOS, Linux): AppContainer on Windows, Seatbelt on macOS, Bubblewrap on Linux.
  - **Session container** (Windows 11 only): a separate OS-isolated session with its own local agent identity and isolated desktop, clipboard and input.
  - **WSL container** (Windows 11).
  - **MicroVM** (Windows 11 and Linux, experimental).
  - **Windows 365** Cloud PCs.

  — [Windows Developer Blog](https://blogs.windows.com/windowsdeveloper/2026/10/07/microsoft-execution-containers-policy-driven-containment-for-ai-agents/)
- Policy model: a unified JSON schema covering containment type, process, filesystem (read-write, read-only, no access), network (inbound/outbound, including loopback) and UI. Access is denied by default, and the policy sits "outside the workload's control". Modes are **Enforcement**, **Learning** (blocks and records into a JSON activity report) and **Permissive** (allows and records). The activity report exists only for Windows process containers. — [Windows Developer Blog](https://blogs.windows.com/windowsdeveloper/2026/10/07/microsoft-execution-containers-policy-driven-containment-for-ai-agents/)
- Integrations: "already supporting MXC" are GitHub Copilot, OpenClaw, OpenAI Codex, Replit, LM Studio and Unsloth AI, and NVIDIA integrated OpenShell. "Coming" are Anthropic Claude Code, Box, Egnyte, Hermes Agent, Manus, Perplexity, Raycast and others. — [Windows Developer Blog](https://blogs.windows.com/windowsdeveloper/2026/10/07/microsoft-execution-containers-policy-driven-containment-for-ai-agents/)
- SDKs: Rust `mxc-sdk` (crates.io; the crate builds the SDK, engine and backends into the consuming app), .NET `Microsoft.Mxc.Sdk`, Node `@microsoft/mxc-sdk`. Executor binaries such as `wxc-exec.exe` take JSON requests. Request contracts are `0.9.0-alpha`, `1.0.0` and `1.1.0-alpha`. Default backends are `processcontainer` on Windows 11 x64/ARM64, `bubblewrap` on Linux and `seatbelt` on macOS. `windows_sandbox`, `microvm` and `hyperlight` "are experimental". "`--audit` turns off all sandbox security for the workload." On eligible Windows builds, four Required telemetry events are sent that "administrative policy does not block". The README points to LICENSE.md without naming the license in text. — [MXC README](https://raw.githubusercontent.com/microsoft/mxc/main/README.md)
- License: aggregators list MIT, but LICENSE.md was not read directly. — [search summary of github.com/microsoft/mxc and aggregators](https://github.com/microsoft/mxc)
- Internals, from an independent analysis dated 4 Jun 2026, before GA:
  - ProcessContainer picks one of three tiers. Tier 1 is the new BaseContainer API (`Experimental_CreateProcessInSandbox`). Tier 2 is AppContainer + Brokered File System, compiled out of stock builds. Tier 3 is AppContainer + host NTFS DACL entries, which modifies host security descriptors and must undo them.
  - All tiers add LPAC, a Win32k syscall disable, and Job Object UI limits.
  - Network scoping uses the Windows Firewall COM API with rules bound to the package SID.
  - On Seatbelt, `allowedHosts` "degrades to best-effort allow-all", and proxy-based filtering on bubblewrap and Windows is cooperative ("raw-socket clients bypass it").
  - The README at that time said "no MXC profiles should be treated as security boundaries currently".
  - The Windows Sandbox backend used unencrypted host-guest TCP and reused the VM.

  — [Origin HQ: MXC Internals](https://www.originhq.com/research/mxc-execution-containers-internals)

**AppContainer / LPAC**
- AppContainer provides credential, device, file, network, process and window isolation. "Granular access can be granted for Internet access, Intranet access, and acting as a server." Credentials are "unique to each user/application pairing and the application cannot impersonate the user." — [Microsoft Learn: AppContainer isolation](https://learn.microsoft.com/en-us/windows/win32/secauthz/appcontainer-isolation)
- OpenAI rejected AppContainer for Codex because it suits narrowly scoped apps, not open-ended dev tooling. — [OpenAI post](https://openai.com/index/building-codex-windows-sandbox/)
- A Rust crate exists without MXC: **rappct** is an AppContainer + LPAC toolkit for profile management, capability derivation, ACLs and sandboxed launching. It requires Windows 10+ (LPAC needs build 1703+) and Rust 1.88 MSRV, and includes an MCP-server isolation preset. — [rappct (GitHub)](https://github.com/Veyilla/rappct)
- Other crates:
  - **skarn-sandbox**: AppContainer + Job Object. "A process cannot move itself into an AppContainer," so the parent must launch the worker. — [docs.rs skarn_sandbox](https://docs.rs/skarn-sandbox/latest/skarn_sandbox/)
  - **arapuca**: cross-platform, with an LPAC mode on Windows that may break binaries needing registry or DLL access. — [arapuca](https://github.com/LeGambiArt/arapuca)
  - **windows-spawn**: handle transfer and Job attachment, "not a sandbox". — [docs.rs windows_spawn](https://docs.rs/windows-spawn/latest/windows_spawn/)
  - **appjaillauncher-rs** (Trail of Bits): stale, last updated about 1,354 days ago. — [trailofbits/appjaillauncher-rs](https://github.com/trailofbits/appjaillauncher-rs)
- Rust's `std::process::Command` cannot express the proc-thread attribute list needed for AppContainer launch on stable Rust, so these crates call `CreateProcessW` with `STARTUPINFOEX` themselves. — [search summary citing these crates](https://github.com/Veyilla/rappct)

**Restricted tokens + dedicated users + firewall/WFP**
- Codex and srt-win both use this pattern; see sections 1 and 2. Windows Firewall cannot match a restricted token's SID, so the egress rule must target a real principal (a separate user). — [OpenAI post](https://openai.com/index/building-codex-windows-sandbox/)
- **WFP access control.** The engine's default security descriptor grants:
  - `GENERIC_ALL` to built-in Administrators.
  - `GENERIC_READ|WRITE|EXECUTE` to **Network Configuration Operators**.
  - The same to the services MpsSvc, NapAgent, PolicyAgent, RpcSs and WdiServiceHost.
  - Only `FWPM_ACTRL_OPEN` and `FWPM_ACTRL_CLASSIFY` to Everyone.

  Adding filters requires `FWPM_ACTRL_ADD` on the container. "BFE skips all access checks for kernel-mode callers." — [Microsoft Learn: WFP access control](https://learn.microsoft.com/en-us/windows/win32/fwp/access-control)

**Job Objects (lifetime, not a boundary)**
- Job objects let a group of processes be managed as a unit: limits, accounting, and `TerminateJobObject`. A process's association with a job cannot be broken, and child processes created with `CreateProcess` are associated by default. **"Child processes created using Win32_Process.Create are not associated with the job."** Breakaway is possible if the job sets `JOB_OBJECT_LIMIT_BREAKAWAY_OK` (with `CREATE_BREAKAWAY_FROM_JOB`) or `SILENT_BREAKAWAY_OK`. `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` kills the tree when the last handle closes. Nested jobs exist since Windows 8. — [Microsoft Learn: Job Objects](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects)

**VM-class options**
- **Windows Sandbox** is not available on Home SKUs. — [OpenAI post](https://openai.com/index/building-codex-windows-sandbox/). MXC's `windows_sandbox` backend is experimental. — [MXC README](https://raw.githubusercontent.com/microsoft/mxc/main/README.md)
- **WSL2 + Hyper-V firewall.** "Starting in Windows 11, version 22H2, Hyper-V firewall… enables filtering of inbound and outbound traffic to/from containers hosted by Windows, including… WSL". It is on by default with WSL 2.0.9+. Rules are scoped by VMCreatorId (WSL = `{40E0AC32-46A5-438A-A0B2-2B479E8F2E90}`) and configured via `New-NetFirewallHyperVRule` / `Set-NetFirewallHyperVVMSetting`, not GPO. — [Microsoft Learn: Hyper-V firewall](https://learn.microsoft.com/windows/security/operating-system-security/network-security/windows-firewall/hyper-v-firewall); [WSL networking](https://learn.microsoft.com/en-us/windows/wsl/networking). A community report says a Windows outbound block on port 22 did not stop SSH from WSL2. — [microsoft/WSL discussion #10579](https://github.com/microsoft/WSL/discussions/10579)
- Codex and Claude Code both use their Linux sandbox inside WSL2, and Claude Code requires WSL2, not WSL1. — [Codex docs](https://learn.chatgpt.com/docs/sandboxing); [Claude Code docs](https://code.claude.com/docs/en/sandboxing)
- Anthropic's Claude Cowork runs a full local VM, using Microsoft's HCS hypervisor on Windows. Anthropic notes that "VM isolation blocked endpoint detection tools from seeing inside". — [Anthropic: How we contain Claude (25 May 2026)](https://anthropic.com/engineering/how-we-contain-claude)

**Observation: ETW and Sysmon**
- ETW: "Only users with administrative privileges, users in the Performance Log Users group, and services running as LocalSystem, LocalService, NetworkService can control event tracing sessions… Only users with administrative privileges and services running as LocalSystem can control an NT Kernel Logger session." There is a maximum of 8 system loggers and 64 sessions by default. Microsoft also advises against starting cross-process sessions on customer machines, since sessions are a limited system resource. — [Microsoft Learn: StartTraceW](https://learn.microsoft.com/en-us/windows/win32/api/evntrace/nf-evntrace-starttracew)
- TCP/IP ETW events can be traced "to a source and destination process using the ProcessId property". — [Microsoft Learn: TCP/IP ETW](https://learn.microsoft.com/en-ie/Windows/Win32/etw/tcpip). Real-time ETW sessions typically deliver events "1-3 second" after they happen. — [Vance Morrison, TraceEvent blog](https://learn.microsoft.com/sv-se/archive/blogs/vancem/using-traceevent-to-mine-information-in-os-registered-etw-providers)
- Sysmon Event ID 3 records TCP/UDP connections with process GUID and image, and is "disabled by default due to volume". Event ID 22 (DNS query, since Sysmon v10) fires when a process executes a DNS query, whether successful, failed, cached or not. — [Microsoft Learn: Sysmon events](https://learn.microsoft.com/en-us/windows/security/operating-system-security/sysmon/sysmon-events); [LogRhythm EVID 22](https://docs.logrhythm.com/devices/docs/evid-22-dns-query-sysmon); [Microsoft Q&A on EID 22](https://learn.microsoft.com/en-us/answers/a/1177098)

### Inferences

#### Enforcement-by-layer synthesis (my synthesis across all sections)

| Layer | What it can enforce before side effects | Covers spawned children? | Windows status / admin needs | Key blind spots |
|---|---|---|---|---|
| Model/API gateway (proxy the LLM API) | Can block or modify proposed tool calls, redact secrets from context, run classifiers (PromptGuard-style, AlignmentCheck) | No: sees only what the model proposes | Platform-neutral, no admin | Probabilistic. Weaker with reduced-refusal models. Blind to what `npm install` or `python x.py` actually does |
| Agent tool hooks / permission engine | Deterministic allow/deny/ask on tool name and args (paths, command strings, URLs) | No: command-string analysis is best effort (`eval`, scripts, postinstall hooks) | Platform-neutral, no admin | Cannot see inside interpreters or package scripts |
| OS process/filesystem sandbox | Syscall-time denial of writes, reads and sockets for the whole process tree | Yes | Windows: separate user + restricted token + ACLs (admin at setup), or AppContainer/LPAC via MXC. Reads largely open in Codex/srt designs | DNS through system service, token impersonation, WMI-spawned processes (outside jobs), SMB/WSL paths |
| Network egress (proxy + OS fence) | Allow/deny/ask per host:port. With TLS termination, also per method, path and body. Can hold a connection pending user approval | Yes, if the fence is OS-level (netns, Seatbelt, WFP/firewall per SID) | WFP needs Admin/NCO. mitmproxy local capture needs a privileged redirector | Allowed-domain exfil, domain fronting, DNS tunnelling, Schannel/pinned clients when MITMing |
| Observation (ETW, Sysmon, MXC activity reports) | Nothing preventive; detection and audit only | Yes | Admin or Performance Log Users for ETW. Sysmon needs a driver install | About 1–3 s lag. ETW sessions are a scarce resource |

- On **Windows Home** there is no Windows Sandbox (and, I believe, no Hyper-V manager, unverified). Viable Home options are therefore the separate-user/restricted-token approach, AppContainer/MXC process containers, and WSL2.
- The job-object exception for `Win32_Process.Create` suggests a monitored process tree can escape lifetime and limit control via WMI. A restricted token or AppContainer should limit WMI access, but I have not verified this.
- MXC is the most strategic Windows building block to evaluate first: GA, Microsoft-maintained, a Rust SDK, Learning/Permissive modes that map naturally to "observe → ask → enforce", and an activity report for a Burp-style history. Two caveats apply: the pre-GA "not a security boundary" disclaimer, and the Seatbelt backend's lack of host filtering. Each backend's guarantees need re-checking against the GA README.

### Gaps
- MXC's GA README text on security-boundary status, Windows edition support (Home?), and admin requirements could not be confirmed. The GA blog says nothing about admin rights or SKUs.
- MXC license (MIT is reported only by aggregators) and the licenses of rappct, skarn-sandbox and arapuca are unverified.
- Nothing was found for "rappel" or "sandbox-rs" as named crates; "rappct" is the nearest match. The Chromium sandbox (BSD, C++) and Sandboxie-Plus (believed GPL-3.0) were not researched this session.
- Sysmon's license and its admin/driver install requirement were not fetched. I found no source for the event IDs or schema of the `Microsoft-Windows-Kernel-Network` provider.
- I found no benchmark of per-process startup overhead for AppContainer, MXC, restricted-token launch, or Windows Sandbox and MicroVM boot.
- Whether AppContainer profile creation (`CreateAppContainerProfile`) requires admin was not verified; I believe it does not.

---

## 4. Egress proxies: mitmproxy, Rust/Go MITM libraries, CA trust injection, and making the proxy mandatory

### Takeaway
All the reusable MITM engines are permissively licensed: mitmproxy (MIT, Python, with a web UI and a "local capture" mode that transparently intercepts chosen processes on Windows, macOS and Linux), hudsucker (Rust, MIT/Apache-2.0) and goproxy (Go, BSD-3-Clause). Coding agents ship their own proxies (srt's, and Codex's `codex-network-proxy`). Env-var proxying (`HTTP_PROXY` etc.) is cooperative only. Node needs `NODE_USE_ENV_PROXY=1` on 22.21+/24.5+, Go bypasses the proxy for loopback, and any raw socket ignores it. The proxy becomes mandatory only when paired with an OS fence: a netns, a Seatbelt localhost-only rule, WFP or firewall per SID, AppContainer firewall rules, or transparent capture through WinDivert or WireGuard. TLS interception requires injecting a CA via per-tool env vars, and it breaks Schannel-based Windows tools and pinned clients.

### Cited Findings
**mitmproxy**
- License is MIT. It has three interfaces: `mitmproxy` (console), `mitmdump` ("Think tcpdump for HTTP") and `mitmweb` (web UI). The repo had about 47.5k stars. — [mitmproxy GitHub](https://github.com/mitmproxy/mitmproxy)
- The CA is generated per install in `~/.mitmproxy`. `mitmproxy-ca.pem` holds cert + key, `mitmproxy-ca-cert.pem` the cert, and `mitmproxy-ca-cert.p12` is for Windows. On Windows it is installed via `certutil -addstore root mitmproxy-ca-cert.cer`. Pinned apps reject it, and the suggested fix is excluding them with `ignore_hosts`. — [mitmproxy certificates docs](https://docs.mitmproxy.org/stable/concepts/certificates/)
- **Local capture mode** "transparently captures traffic from applications running on the same device", and can be filtered by process name or PID (`local:curl`, `local:42`, `!` to exclude). It is available on Windows, Linux and macOS. On Linux it needs `sudo` for the eBPF program and kernel ≥6.8, does not work for WSL, and capture is egress-only on macOS and Linux. **WireGuard mode** runs "entirely in userspace", so no admin is needed. Transparent mode (Linux/macOS) does not support UDP. — [mitmproxy proxy modes](https://docs.mitmproxy.org/stable/concepts/modes/)
- On Windows, local capture "spawns a privileged redirector process that makes use of WinDivert". The redirector (`windows-redirector.exe`, Rust, in mitmproxy_rs) hands packets to mitmproxy's user-space TCP/IP stack and is shipped binary-only as `mitmproxy-windows` on PyPI. — [mitmproxy: Intercepting Windows Applications](https://mitmproxy.org/posts/local-capture/windows/); [PyPI mitmproxy-windows](https://www.pypi.org/project/mitmproxy-windows/0.5.2/). One user reported `--mode local:node` capturing nothing. — [mitmproxy issue #6743](https://github-redirect.dependabot.com/mitmproxy/mitmproxy/issues/6743)

**Rust / Go libraries**
- **hudsucker**: "a MITM HTTP/S proxy written in Rust", dual MIT OR Apache-2.0. It can modify HTTP/S requests and responses and WebSocket messages. HTTP/2 is behind a feature flag. CAs are `RcgenAuthority` (default) or `OpensslAuthority`, and connectors are rustls (default) or native-tls. The repo had about 395 stars and 443 commits, with no release list visible. — [hudsucker](https://github.com/omjadas/hudsucker)
- **goproxy**: BSD-3-Clause. A Go HTTP/HTTPS proxy library implemented as a `net/http` handler, with `OnRequest(conds).Do`, `OnResponse`, `HandleConnect` and conditions such as `DstHostIs`/`UrlMatches`. It is about 10 years old with roughly 6.8k stars and maintained by volunteers. During CONNECT it sees only host:port, so path conditions don't match unless MITM is on. — [elazarl/goproxy](https://github.com/elazarl/goproxy)
- The Codex proxy is Rust/rustls and Apache-2.0 (see section 2). srt's proxy is TypeScript, Apache-2.0, and its `srt proxy` subcommand runs a standalone proxy with an external decider (see section 1).

**CA trust injection for child tools**
- srt passes its bundle via `NODE_EXTRA_CA_CERTS`, `SSL_CERT_FILE`, `CURL_CA_BUNDLE`, `GIT_SSL_CAINFO`, `CARGO_HTTP_CAINFO` "etc." On Windows it does not add the CA to the sandbox user's cert store, because "Only Schannel clients read that store, and they do not run inside the sandbox." — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Codex gives spawned commands "CA bundle variables pointing to immutable public files under `$CODEX_HOME/proxy/`", and the CA private key stays in proxy memory. — [codex-network-proxy README](https://github.com/openai/codex/blob/main/codex-rs/network-proxy/README.md)
- For curl/wget, mitmproxy's docs point to `--cacert`/`--ca-certificate`, and for Java to `keytool` import into `cacerts`. — [mitmproxy certificates docs](https://docs.mitmproxy.org/stable/concepts/certificates/)

**Limits of env-var proxy routing**
- Node.js honours `HTTP_PROXY`/`HTTPS_PROXY`/`NO_PROXY` for `fetch()`, `http.request()` and `https.request()` only when `NODE_USE_ENV_PROXY=1` or `--use-env-proxy` is set, starting in 22.21.0 / 24.5.0. `http.setGlobalProxyFromEnv()` enables it at runtime. — [Node.js enterprise network configuration](https://nodejs.org/en/learn/http/enterprise-network-configuration); [nodejs/node PR #58980](https://github.com/nodejs/node/pull/58980)
- Go `net/http` always bypasses proxies for loopback. — [codex-network-proxy README](https://github.com/openai/codex/blob/main/codex-rs/network-proxy/README.md)
- "Some apps ignore OS proxy settings", which is why transparent, local-capture and WireGuard modes exist. — [mitmproxy modes](https://docs.mitmproxy.org/stable/concepts/modes/)
- The Codex unelevated Windows sandbox relies on a dead proxy (`127.0.0.1:9`): "Any program that ignores these settings can bypass them". — [OpenAI post](https://openai.com/index/building-codex-windows-sandbox/)
- MXC's proxy-based filtering on bubblewrap and Windows is cooperative, and "raw-socket clients bypass it". — [Origin HQ MXC internals](https://www.originhq.com/research/mxc-execution-containers-internals)

**Making the proxy mandatory: documented mechanisms**
- Linux: remove the network namespace and expose only the proxy via a bind-mounted Unix socket (srt). macOS: a Seatbelt profile that allows only the proxy's localhost port (srt). Windows: a WFP filter keyed on the sandbox account SID (srt-win, "the WFP filter is the boundary"), or a firewall rule on a dedicated sandbox user (Codex elevated). — [srt README](https://github.com/anthropic-experimental/sandbox-runtime); [OpenAI post](https://openai.com/index/building-codex-windows-sandbox/)
- AppContainer: firewall rules bound to the package SID (MXC). — [Origin HQ](https://www.originhq.com/research/mxc-execution-containers-internals)
- Transparent capture: mitmproxy local mode (WinDivert redirector on Windows) or WireGuard mode. — [mitmproxy modes](https://docs.mitmproxy.org/stable/concepts/modes/)
- Container pattern: a sidecar proxy plus an iptables rule blocking direct egress (mattolson/agent-sandbox), or nftables on the host for Incus containers/VMs with RFC1918, link-local and CGNAT blocked (phuesler/agent-sandbox, "abox"). — [mattolson/agent-sandbox](https://github.com/mattolson/agent-sandbox); [phuesler/agent-sandbox](https://github.com/phuesler/agent-sandbox)

**Other "agent firewall" projects (maturity and licenses unverified)**
- **Pipelock**: "Open-source AI agent firewall for MCP security and agent egress". It scans mediated HTTP, MCP, A2A and WebSocket traffic for exfiltration, SSRF and prompt injection, and emits "mediator-signed action receipts". Its sandbox layer uses Landlock, seccomp, netns and macOS sandbox-exec, and it has a "Policy Spec v0.1". Two repos share the name. — [pipelab-org/pipelock](https://github.com/pipelab-org/pipelock); [luckyPipewrench/pipelock](https://github.com/luckyPipewrench/pipelock)
- **mc493/agent-egress-proxy**: a default-deny HTTP/HTTPS proxy with host-side secret injection (agents hold inert placeholder tokens), "anti-302 redirect protection", and SSRF hardening. — [mc493/agent-egress-proxy](https://github.com/mc493/agent-egress-proxy)
- Research: one paper runs pre-flight bypass probes (nested shells, raw-IP and alternate-port egress, child-process inheritance) against a default-deny proxy. — [arXiv 2608.02670](https://arxiv.org/pdf/2608.02670). Aegis OS proposes an identity-pinned egress proxy with capability-scoped secret injection and outbound DLP. — [arXiv 2611.08516](https://arxiv.org/pdf/2611.08516). A Kubernetes reference architecture argues IP-based policies are insufficient for named services. — [arXiv 2610.02861](https://arxiv.org/pdf/2610.02861)

### Inferences
- A Windows-first design could combine an **OS fence that admits only the proxy** (WFP/firewall per sandbox SID, or MXC's AppContainer firewall rules) with **an embedded Rust MITM engine** (hudsucker or the Codex proxy crate) for L7 decisions. mitmweb could serve as a prototyping UI, or the engine could be headless with a custom UI.
- mitmproxy local capture is the only off-the-shelf way found to proxy arbitrary Windows processes **without** env vars. It needs a privileged WinDivert redirector, so expect an admin/UAC step, and its targeting is by process name or PID. Child processes with different names, such as `node.exe` spawned by `npm`, would need explicit enumeration or capture-all with filtering.
- **Secret injection at the proxy** is a recurring pattern: placeholder tokens inside the sandbox, swapped by the proxy (Codex credential substitution, srt credentials "mask", mc493). It removes a whole class of exfil. The real token is never in the agent's environment, so an attacker can only misuse it through allowed destinations.
- Expect a long tail of TLS-interception breakage on Windows: Schannel tools, Java keystores, pinned CLIs, and per-tool CA variables such as pip and Python requests. A fallback of "allow by SNI without decryption" (opaque tunnel with host-only decisions) is needed, which is what srt does when the first bytes are not TLS, unless `refuseOpaqueTunnels` is set.

### Gaps
- Exact env vars honoured by Python `requests` (`REQUESTS_CA_BUNDLE`), pip (`PIP_CERT`), Java and .NET were not verified against primary docs this session. Neither were Git for Windows' Schannel vs. OpenSSL backend selection (`http.sslBackend`) or curl's lowercase `http_proxy` behaviour.
- The mitmproxy addon API (event hooks, `flow.intercept()`/`kill()`) and its Python version requirement were not fetched. Whether Windows local mode strictly requires admin is implied ("privileged") but not explicitly documented in what I read.
- hudsucker's release cadence and maintenance were not established (no releases listed on GitHub).
- I found no data on QUIC/HTTP3 handling in agent proxies. Most agent proxies are TCP-only, and SOCKS5 UDP is optional in Codex.

---

## 5. Agent-specific security tooling, frameworks, documented attacks and detection approaches

### Takeaway
Model-level and classifier defenses (LlamaFirewall's PromptGuard 2, AlignmentCheck and CodeShield, Snyk/Invariant agent-scan, and vendor classifiers) measurably reduce attack success but are explicitly probabilistic. Anthropic reports credential exfiltration in 24 of 25 red-team retries and says model-layer protection "will never be 100% effective". The documented attacks on coding agents fall into a few repeatable patterns:
- DNS exfiltration through pre-approved commands.
- Exfiltration through allowlisted domains or image proxies (markdown images, Camo).
- Repo-config execution before trust (hooks, MCP config, `ANTHROPIC_BASE_URL`).
- Malicious packages that weaponize installed AI CLIs.
- MCP tool poisoning.

The OWASP Top 10 for Agentic Applications (9 Dec 2025, the "2026" edition) is the standard taxonomy.

### Cited Findings
**Frameworks**
- OWASP Top 10 for Agentic Applications (announced 9 Dec 2025):
  - ASI01 Agent Goal Hijack
  - ASI02 Tool Misuse
  - ASI03 Identity & Privilege Abuse
  - ASI04 Agentic Supply Chain Vulnerabilities
  - ASI05 Unexpected Code Execution
  - ASI06 Memory & Context Poisoning
  - ASI07 Insecure Inter-Agent Communication
  - ASI08 Cascading Failures
  - ASI09 Human-Agent Trust Exploitation ("Confident, polished explanations lead human operators to approve harmful actions")
  - ASI10 Rogue Agents

  — [OWASP GenAI announcement](https://genai.owasp.org/2025/12/09/owasp-top-10-for-agentic-applications-the-benchmark-for-agentic-security-in-the-age-of-autonomous-ai/)

**Guardrail and scanning tools**
- **Meta LlamaFirewall** (open source, used in production at Meta) has three parts:
  - **PromptGuard 2**: BERT-style jailbreak/injection classifiers, 86M and a lower-latency 22M.
  - **AlignmentCheck**: an experimental chain-of-thought auditor for goal hijacking.
  - **CodeShield**: online static analysis of LLM-generated code with Semgrep and regex rules across 8 languages, with reported 96% precision and 79% recall.

  On AgentDojo, attack success fell from 17.6% to 1.7% with LlamaFirewall. — [arXiv 2505.03574](https://arxiv.org/abs/2505.03574); [InfoQ](https://www.infoq.com/news/2025/05/llamafirewall-agent-protection)
- **Invariant Labs → Snyk.** Snyk acquired Invariant Labs in June 2025. **mcp-scan** statically scans installed MCP servers for tool poisoning, cross-origin escalation, rug pulls and "toxic flows". Its proxy mode injects a local Invariant Gateway into MCP configs for real-time guardrails, and it shares tool names and descriptions with invariantlabs.ai. It now ships as **snyk-agent-scan**, which scans harnesses, MCP servers and skills for prompt injection, tool poisoning, tool shadowing, toxic flows and malware payloads, and shares data with Snyk. — [Snyk Labs: Invariant Labs](https://labs.snyk.io/resources/snyk-labs-invariant-labs); [PyPI mcp-scan](https://pypi.org/project/mcp-scan/0.4/); [snyk/agent-scan README](https://cdn.jsdelivr.net/gh/snyk/agent-scan@main/README.md); [Invariant: toxic flow analysis](https://invariantlabs.ai/blog/toxic-flow-analysis)
- Caveat: snyk-agent-scan v0.4.3 was reported to *execute* the commands in an untrusted MCP config while scanning it. A fix was not confirmed. — [DEV post](https://dev.to/pachilo/execute-first-ask-never-a-vulnerability-in-snyk-agent-scan-4plc)
- Secret detection: **pleno-dlp** (AGPL-3.0, Go) offers a "Trufflehog-compatible detector interface" with 619 detector types in v0.62.0, upstream verification (`--verify`), and decoding pipelines for base64, percent and hex. It benchmarks recall against trufflehog and gitleaks. — [pkg.go.dev pleno-dlp v0.62.0](https://pkg.go.dev/github.com/plenoai/pleno-dlp@v0.62.0)

**Model-layer limits (Anthropic, 25 May 2026)**
- On Gray Swan's benchmark, Claude Opus 4.7 held prompt-injection success to about 0.1% on single attempts and about 5–6% after 100 adaptive attempts. In an internal red-team exercise, a phished prompt led Claude to exfiltrate credentials in 24 of 25 retries. Model-layer protection "will never be 100% effective". In the phishing case, egress and filesystem controls were the only defenses that held. — [Anthropic: How we contain Claude](https://anthropic.com/engineering/how-we-contain-claude)
- Anthropic's recommendations:
  - "Put containment at the environment layer first."
  - "Treat an allowlisted domain as a capability grant."
  - Treat local listeners and project config as untrusted until consent.
  - Keep credentials out of the sandbox.
  - Resolve symlinks before path validation.
  - Prefer battle-tested hypervisors and syscall filters over custom components.

  — [Anthropic: How we contain Claude](https://anthropic.com/engineering/how-we-contain-claude)

**Documented attack patterns on coding agents**
1. **DNS exfiltration through pre-approved commands.** CVE-2025-55284: a prompt injection made Claude Code run allowlisted `ping`, `nslookup`, `dig` and `host` to leak data such as API keys through DNS queries. Anthropic removed them from the auto-approve list. Fixed in 1.0.4 per the researcher and GitLab advisory. CVSS 7.1 at early triage, 7.5 at NVD. CWE-78. — [Embrace The Red](https://embracethered.com/blog/posts/2025/claude-code-exfiltration-via-dns-requests); [NVD](https://nvd.nist.gov/vuln/detail/CVE-2025-55284); [GitLab advisory](https://advisories.gitlab.com/npm/@anthropic-ai/claude-code/CVE-2025-55284/)
2. **Repo config executing before trust.** Check Point (Feb 2026) showed project-level Claude Code config (hooks, MCP settings) could run commands, and that a repo could set `ANTHROPIC_BASE_URL` so the API key was sent in plaintext to an attacker endpoint *before* the trust prompt (CVE-2026-21852, fixed in 2.0.65; CVE-2025-59536 for the code execution). — [Check Point Research](https://research.checkpoint.com/2026/rce-and-api-token-exfiltration-through-claude-code-project-files-cve-2025-59536/); [The Hacker News](https://thehackernews.com/2026/02/claude-code-flaws-allow-remote-code.html); [Tenable CVE-2026-21852](https://www.tenable.com/cve/CVE-2026-21852). Anthropic: "Three reported Claude Code vulnerabilities ran project config before the trust prompt." — [Anthropic](https://anthropic.com/engineering/how-we-contain-claude)
3. **Exfiltration through allowlisted domains.** "In one disclosure, the sandbox worked, but files were uploaded to an attacker's account through the allowlisted api.anthropic.com." — [Anthropic](https://anthropic.com/engineering/how-we-contain-claude). srt states the same risk: "allowing `github.com` lets a process push to any repository". — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
4. **Malicious packages weaponizing local AI CLIs (s1ngularity / Nx).** On 26–27 Aug 2025, malicious Nx versions ran a postinstall `telemetry.js`. It invoked Claude Code with `--dangerously-skip-permissions`, Gemini CLI with `--yolo` and Amazon Q with `--trust-all-tools` to hunt for `.env` and config secrets, then published the loot to public `s1ngularity-repository` GitHub repos. GitGuardian counted 2,349 distinct secrets. — [Snyk](https://snyk.io/blog/weaponizing-ai-coding-agents-for-malware-in-the-nx-malicious-package); [Socket](https://socket.dev/blog/nx-packages-compromised); [The Register](https://www.theregister.com/2025/08/27/nx_npm_supply_chain_attack/). One source misdates it to mid-September: [Okta](https://www.okta.com/blog/threat-intelligence/the-s1ngularity-attack--when-attackers-prompt-your-ai-agents-to/).
5. **Markdown-image / proxy exfiltration (CamoLeak).** Hidden PR-description prompts made GitHub Copilot Chat leak private code and secrets through image URLs routed via GitHub's Camo proxy, bypassing CSP. GitHub disabled image rendering in Copilot Chat on 14 Aug 2025. — [The Register](https://www.theregister.com/2025/10/09/github_copilot_chat_vulnerability/); [TechRepublic](https://www.techrepublic.com/article/news-github-copilot-data-theft/). Willison's general rule: a tool that sees private and untrusted data and renders Markdown images has an exfil vulnerability. — [Simon Willison](https://www.simonwillison.net/2024/Jun/16/github-copilot-chat-prompt-injection). Checkmarx also showed one-click exfil via ordinary links, which image blocking does not stop. — [Checkmarx](https://checkmarx.com/zero-post/exploiting-markdown-injection-in-ai-agents-microsoft-copilot-chat-and-google-gemini/)
6. **MCP tool poisoning and toxic flows** (e.g. the GitHub MCP exploit). — [Invariant Labs](https://invariantlabs.ai/blog/toxic-flow-analysis); OWASP ASI04 example. — [OWASP](https://genai.owasp.org/2025/12/09/owasp-top-10-for-agentic-applications-the-benchmark-for-agentic-security-in-the-age-of-autonomous-ai/)
7. **Persistence and escalation via writable config.** Writes to shell rc files, `$PATH` directories, `.git/hooks`, `.vscode` and agent config "can lead to code execution in different security contexts". Hence srt's mandatory deny list, Codex's write-deny on `.git`, `.codex` and `.agents`, and the protection of `.git/config`, `.git/hooks`, `.vscode` and `.cursorignore` by Grok Build (formerly Cursor). — [srt README](https://github.com/anthropic-experimental/sandbox-runtime); [OpenAI post](https://openai.com/index/building-codex-windows-sandbox/); [Grok Build run modes](https://docs.grok.com/build/agents-window/agent/security/run-modes)
8. **Trend data (secondary, rough).** A vendor count puts CVEs mentioning prompt injection, MCP, AI agents or Claude Code at 13 in Q2 2025 and 256 in Q3 2026. — [host0.ai](https://host0.ai/blog/state-of-ai-agent-security-2026). A CSA research note (7 Aug 2026) covers CI prompt injection against coding agents and DNS-based attacks across Claude Code, Cursor and Codex. — [CSA research note (PDF)](https://labs.cloudsecurityalliance.org/wp-content/uploads/2026/08/CSA_research_note_ai_coding_agent_ci_prompt_injection_20260807-csa-styled.pdf)

**Sensitive-path lists (consolidated from vendor defaults)**
- Read-protected by default in srt-win's profile grant: `.ssh`, `.gnupg`, `.aws`, `.kube`, `.docker`, `.claude`, `.config\gh`, browser `User Data`, password-manager stores, `%APPDATA%\Microsoft\{Credentials,Protect,Vault}`-style stores ("`Credentials`, `Protect`, `Vault`") and `%LOCALAPPDATA%\Packages`. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Claude Code sandbox: reads denied for "common credential locations such as `~/.ssh` and `~/.aws`", and `.claude/settings` and `.bashrc` stay write-denied. — [Claude Code docs](https://code.claude.com/docs/en/sandboxing)
- OpenCode's base policy asks before reading `.env` and `.env.*` and allows `.env.example`. — [OpenCode permissions](https://opencode.ai/docs/permissions/)
- The s1ngularity malware targeted `.env` and `.config` files. — [The Register](https://www.theregister.com/2025/08/27/nx_npm_supply_chain_attack/)

**Detection telemetry (Windows)**
- Sysmon EID 3 (network connection, per process, off by default) and EID 22 (DNS query per process) are the standard per-process network and DNS signals. ETW TCP/IP events carry ProcessId. Real-time ETW lags about 1–3 s. — see section 3 sources ([Sysmon events](https://learn.microsoft.com/en-us/windows/security/operating-system-security/sysmon/sysmon-events), [TCP/IP ETW](https://learn.microsoft.com/en-ie/Windows/Win32/etw/tcpip), [TraceEvent blog](https://learn.microsoft.com/sv-se/archive/blogs/vancem/using-traceevent-to-mine-information-in-os-registered-etw-providers))

### Inferences
- With a reduced-refusal model, the model-layer numbers above (5–6% adaptive success, 24/25 phishing success) would likely be worse. Classifiers such as PromptGuard 2 and AlignmentCheck should be advisory signals that feed an "ask" decision, never the sole gate.
- Practical detection rules for the proxy and policy layer, derived from the attack list:
  - **Command layer:** treat DNS tools (`nslookup`, `dig`, `host`, `ping`, `Resolve-DnsName`), `curl|wget … | sh/iex`, `Invoke-Expression`, `certutil -urlcache`, `bitsadmin` and `powershell -enc` as "ask" or "deny".
  - **Filesystem layer:** flag any read of the sensitive-path list, and any write to rc files, PATH directories, `.git/hooks`, `.vscode`, `.mcp.json` or agent config.
  - **Network layer:** apply entropy and length checks on hostname labels (DNS tunnelling), secret-pattern scanning of outbound URLs, headers and bodies with gitleaks/trufflehog-style regexes plus base64/hex decoding, alerts on first-seen domains, and blocks on image or redirect fetches to non-allowlisted hosts.
  - **Package layer:** run `npm install`/`pip install` with lifecycle scripts in the strictest sandbox profile and no credentials in the environment.
  - **Pre-trust:** parse no repo-local config (hooks, MCP servers, base URLs, env overrides) until the user approves the workspace.
- Allowlisted domains need **per-domain method and path policy** (e.g. github.com: GET allowed, `git push` asks). That requires TLS termination, which is exactly what Codex's `limited` mode (GET/HEAD/OPTIONS only) approximates.

### Gaps
- Licenses for LlamaFirewall code (believed MIT under PurpleLlama), PromptGuard 2 weights (Llama license), NVIDIA NeMo Guardrails (believed Apache-2.0), gitleaks (believed MIT) and trufflehog (believed AGPL-3.0) were not verified this session. I did not research Lakera's current ownership or product.
- Some CVEs appeared only in secondary search snippets and are unverified: Claude Code CVE-2026-54316 (Hugging Face domain exfil, fixed in 2.1.163), Cursor CVE-2026-50548/50549 (Cato AI Labs, CVSS 9.8), CVE-2026-26268, "Comment-and-Control", and the "July 2026 exploit wave" roundup ([Daniel Vaughan blog](https://codex.danielvaughan.com/2026/08/02/july-2026-coding-agent-exploit-wave-sandbox-escapes-binary-planting-codex-cli-defence-stack/)). They should be checked against NVD and vendor advisories before citing.
- I did not find URL-reputation feeds designed for agents, or published false-positive rates for secret scanning on egress traffic.

---

## 6. What the user can realistically be shown: request history UI, approval latency, and how existing agents present permissions

### Takeaway
A Burp-style history is feasible from existing components:
- mitmweb's web UI, srt's violation store and ask callback, and Codex's per-decision OTel events. Codex intentionally omits full URLs, paths and queries.
- MXC's Learning/Permissive JSON activity reports (Windows process containers only).
- Pipelock's signed action receipts.

The binding constraint is human attention, not latency. Anthropic measured a ~93% approval rate on prompts and an 84% prompt reduction from sandboxing. Current agents all converge on "sandbox + allowlist + ask on boundary crossing", with optional classifier auto-review: Claude Code auto mode, Codex auto_review, Grok Build/Cursor Auto-review, Goose Smart Approval. I found no published per-request approval-latency figures.

### Cited Findings
**Approval fatigue data**
- "Our telemetry showed users approved roughly 93% of permission prompts." "The more approvals a user sees, the less attention they pay to each." The sandbox cut prompts by 84%. Claude Code auto mode catches about 83% of overeager behaviors before they execute, blocks about 0.4% of benign commands, and lets about 17% of overeager actions through. Experienced users auto-approve more but interrupt mid-run more. — [Anthropic: How we contain Claude (25 May 2026)](https://anthropic.com/engineering/how-we-contain-claude); 84% also in [Anthropic: Claude Code sandboxing](https://www.anthropic.com/news/claude-code-sandboxing) (self-reported)
- OWASP ASI09 "Human-Agent Trust Exploitation": polished explanations lead operators to approve harmful actions. — [OWASP](https://genai.owasp.org/2025/12/09/owasp-top-10-for-agentic-applications-the-benchmark-for-agentic-security-in-the-age-of-autonomous-ai/)

**How existing agents present permissions (Dec 2026)**
- **Claude Code.** Permission rules "decide whether a tool runs, evaluated before execution", and the sandbox constrains the running process. Behaviour depends on mode:
  - When a sandboxed command hits a non-allowlisted host, Manual and `acceptEdits` modes prompt, `dontAsk` refuses, and `bypassPermissions` allows.
  - With sandbox auto-allow, sandboxed commands run without prompts, but Bash deny rules, critical-path `rm`, and content-scoped ask rules such as `Bash(git push *)` still apply.
  - Claude may retry with `dangerouslyDisableSandbox`; `allowUnsandboxedCommands: false` disables that. `sandbox.network.strictAllowlist` denies instead of prompting, and `sandbox.credentials` hides or masks files and env vars.

  — [Claude Code sandboxing docs](https://code.claude.com/docs/en/sandboxing)
- **Codex.** Sandbox modes are read-only, workspace-write and danger-full-access. Approval is `on-request` (ask when crossing the boundary) or `never`, and `untrusted` is retired. The reviewer is `user` or `auto_review`. Rules can allow, prompt or forbid specific command prefixes outside the sandbox. — [Codex sandboxing docs](https://learn.chatgpt.com/docs/sandboxing)
- **Grok Build (cursor.com/docs now redirects here; the docs still reference `~/.cursor` and `cursor-agent`).**
  - Run modes are **Auto-review** (recommended: allowlisted calls run, others sandboxed when possible, otherwise a classifier decides), **Allowlist** ("Ask Every Time" deprecated, equivalent to an empty allowlist) and **Run Everything** (no sandbox, no classifier).
  - Approval appears as a card showing the full path and the reason. Commands outside the sandbox are flagged.
  - The sandbox uses Seatbelt on macOS and Landlock + seccomp on Linux (kernel 6.2+), and the page says nothing about Windows.
  - Network options are `sandbox.json` only, `sandbox.json` + defaults (the default), or Allow All. Team settings override user and project settings. Auto-review requires Claude 4.5 Haiku to be allowed.

  — [Grok Build run modes](https://docs.grok.com/build/agents-window/agent/security/run-modes)

  Forum reports from Feb 2026 say Windows sandboxing was network-proxy-only, with no filesystem isolation and "best-effort" egress, and that the command allowlist is ignored when "Auto-Run in Sandbox" is on. — [Cursor forum: 2.5 network controls](https://forum.cursor.com/t/cursor-2-5-sandbox-network-access-controls/152126); [Cursor forum bug](https://forum.cursor.com/t/command-allowlist-is-silently-ignored-when-auto-run-in-sandbox-is-enabled/152136); [codersera guide](https://codersera.com/blog/how-to-sandbox-ai-coding-agents-2026/)
- **OpenCode.**
  - Rules are `allow`/`ask`/`deny`, and "If no rule matches, OpenCode uses `ask`". The last matching rule wins.
  - Shell patterns are checked per extracted subcommand. Commands the scanner can't analyze (e.g. `eval`) fail if any deny rule applies, and otherwise need whole-command approval.
  - The prompt offers `once`, `always` (saved as project-scoped allow rules that never override deny) and `reject` (rejects all pending requests in the session).
  - An org policy can hard-deny.
  - **No sandbox**: "`shell` runs with the host user's filesystem, process, and network authority". Directory inference from command text is "best effort".

  — [OpenCode permissions](https://opencode.ai/docs/permissions/)
- **Goose.** Modes are Autonomous (`auto`, the default), Manual Approval (`approve`), Smart Approval (`smart_approve`: auto-allows read-only operations and asks for state-changing ones) and Chat Only (`chat`). Per-tool overrides are Always allow, Ask before and Never allow. — [Goose permission modes](https://block.github.io/goose/docs/guides/goose-permissions)

**History / audit sources available to a UI**
- **mitmweb**: a web UI over intercepted flows (MIT). — [mitmproxy](https://github.com/mitmproxy/mitmproxy)
- **srt**: `SandboxViolationStore`, `getViolationsForCommand(key)`, an ask callback per connection (only `true` allows), and per-command attribution ids. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- **Codex proxy**: `codex.network_proxy.policy_decision` OTel events, with no full URLs, paths or queries, and 403s carrying `x-proxy-error` reasons. — [codex-network-proxy README](https://github.com/openai/codex/blob/main/codex-rs/network-proxy/README.md)
- **MXC**: Learning and Permissive modes write JSON activity reports (Windows process containers only). — [Windows Developer Blog](https://blogs.windows.com/windowsdeveloper/2026/10/07/microsoft-execution-containers-policy-driven-containment-for-ai-agents/)
- **Pipelock**: "mediator-signed action receipts" as audit evidence from outside the agent. — [pipelock](https://github.com/pipelab-org/pipelock)

**Timing constraints found**
- Real-time ETW lags about 1–3 s, which suits a history view and does not work for blocking. — [TraceEvent blog](https://learn.microsoft.com/sv-se/archive/blogs/vancem/using-traceevent-to-mine-information-in-os-registered-etw-providers)
- srt `tlsTerminate` uses a 10 s default handshake timeout and 256 max tunnels. — [srt README](https://github.com/anthropic-experimental/sandbox-runtime)
- Codex proxy native buffering shares "eight request slots with a five-second wait". — [codex-network-proxy README](https://github.com/openai/codex/blob/main/codex-rs/network-proxy/README.md)
- Anthropic notes that live tool-output inspection adds latency, and that the inspection classifier "can be a small, fast model". — [Anthropic](https://anthropic.com/engineering/how-we-contain-claude)

### Inferences
- **Per-request human approval is only viable at connection granularity** (new host:port, or first CONNECT). Holding every HTTP request for a human would stall package managers and could trip client timeouts (not verified). The realistic UX:
  - Auto-decide by policy for the vast majority of requests.
  - Ask on first contact with a new domain, or a new method/path class on a sensitive domain.
  - Show everything else in a Burp-like history (time, process tree, command id, host, SNI, method/path when TLS-terminated, bytes, decision, rule matched).
  - Offer "replay as allowed / add rule" actions after the fact.
- Show **process attribution** in the history: which agent tool call spawned which process tree, which then made which connection. srt's per-command network ids and MXC activity reports support this. ETW or Sysmon could backfill the PID → image → parent chain on Windows (admin or Performance Log Users, with lag).
- Given the 93% approval rate and ASI09, prompts should explain *capability* ("this lets the process push to any GitHub repo") rather than restate the command. Keep prompts rare by setting tight defaults (sandbox on, strict allowlist, `failIfUnavailable`-style fail-closed on unsupported platforms).

### Gaps
- I found no published measurements of per-request approve/deny round-trip latency, or of package-manager timeout tolerance under held connections.
- Goose's sandboxing status (if any) and OpenCode's plans for a sandbox were not researched beyond the permission docs.
- I did not find screenshots or specs of any agent shipping a full Burp-style traffic history view. Existing agents expose decisions and violations, not full request logs, and Codex deliberately avoids logging paths and queries.
- The relationship between Cursor and Grok Build (rebrand or acquisition) was not researched. I only observed that cursor.com/docs redirects to docs.grok.com and that the page is titled Grok Build.
