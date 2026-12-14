//! The model engine: installs and supervises stock llama.cpp `llama-server`, and implements the refusal toggle.
//!
//! Toggle protocol (measured in spike 1a, see spikes/toggle/reports/spike-1a.md):
//! - the profile adapter is loaded at scale 0 with `--lora-scaled <relative path>:0.0`. Never
//!   `--lora-init-without-apply`: in b12977 it applies the adapter at full strength (issue #28674).
//! - the server runs from the app home, so the adapter path is relative: `--lora-scaled` splits on every `:` and
//!   cannot take `C:\...` paths.
//! - every request carries an explicit `"lora":[{"id":0,"scale":s}]`; an omitted or empty list means "server
//!   default", so it is never sent.
//! - each mode is pinned to its own cache slot (`id_slot`): a scale change clears a slot's cache, so a shared slot
//!   re-reads the whole conversation after every switch (5.3 s at 4.7k tokens on the reference laptop) while a slot
//!   per mode keeps both warm (1.4 s, the same as not switching).

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::manners::{self, Manners};
use crate::{download, paths};

pub const ENGINE_BUILD: &str = "b12977"; // llama.cpp v1.1.1

/// The official release file for this system and its SHA-256. Vulkan builds run on NVIDIA, AMD and Intel GPUs.
const ENGINE_FILE: Option<(&str, &str)> = if cfg!(all(windows, target_arch = "x86_64")) {
    Some(("llama-b12977-bin-win-vulkan-x64.zip", "7eb25d19b6279242eadcd6bca45a1ffb2660b7de7fe074014ae6e2dc739c511f"))
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some(("llama-b12977-bin-ubuntu-vulkan-x64.tar.gz", "0c594d3959fc30b3bec61f7a6a488552bc78d97f3793ebd9e96400a4c168381a"))
} else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some(("llama-b12977-bin-macos-arm64.tar.gz", "3eca6041c3a4e1a42c56136c34b88c55f5dc52028b8947f3e688548de1d7b1c9"))
} else {
    None
};

/// Which behavior a request runs with.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(tag = "kind", content = "strength", rename_all = "lowercase")]
pub enum Mode {
    /// The original model, bit for bit (adapter at scale 0, removed from the compute graph).
    Original,
    /// The abliteration file at this strength.
    Unrestricted(f32),
}

impl Mode {
    pub fn scale(&self) -> f32 {
        match self {
            Mode::Original => 0.0,
            Mode::Unrestricted(s) => *s,
        }
    }
    pub fn is_unrestricted(&self) -> bool {
        self.scale() > 0.0
    }
    pub fn label(&self) -> String {
        match self {
            Mode::Original => "Original".into(),
            Mode::Unrestricted(s) => format!("Unrestricted ({s:.3})"),
        }
    }
}

pub fn engine_dir() -> PathBuf {
    paths::engines().join(format!("llama-{ENGINE_BUILD}-vulkan"))
}

pub fn server_exe() -> PathBuf {
    engine_dir().join(if cfg!(windows) { "llama-server.exe" } else { "llama-server" })
}

pub fn installed() -> bool {
    server_exe().exists()
}

/// Downloads the pinned engine build from llama.cpp's official GitHub release and verifies it before unpacking.
pub async fn install(progress: download::Progress<'_>) -> Result<()> {
    if installed() {
        return Ok(());
    }
    let (file, sha256) = ENGINE_FILE.context("There is no ready-made engine for this system. Start llama-server yourself and connect it under Settings, Another engine.")?;
    let url = format!("https://github.com/ggml-org/llama.cpp/releases/download/{ENGINE_BUILD}/{file}");
    let archive = paths::engines().join(file);
    download::fetch(&url, &archive, sha256, progress).await?;
    let dir = engine_dir();
    tokio::task::spawn_blocking(move || -> Result<()> {
        // unpacked next to its final place and then renamed, so a cancelled install never looks complete
        let part = dir.with_extension("part");
        let _ = std::fs::remove_dir_all(&part);
        std::fs::create_dir_all(&part)?;
        if archive.extension().is_some_and(|e| e == "zip") {
            unzip(&archive, &part)?;
        } else {
            // `unpack` refuses entries that would leave the folder
            tar::Archive::new(flate2::read::GzDecoder::new(std::fs::File::open(&archive)?)).unpack(&part)?;
        }
        // the programs may be in a subfolder of the archive
        let name = if cfg!(windows) { "llama-server.exe" } else { "llama-server" };
        let found = find_file(&part, name, 3).context("the engine archive has no llama-server")?;
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::rename(found.parent().unwrap(), &dir)?;
        let _ = std::fs::remove_dir_all(&part);
        std::fs::remove_file(&archive)?;
        Ok(())
    })
    .await??;
    Ok(())
}

fn unzip(archive: &Path, dir: &Path) -> Result<()> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(archive)?)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else { continue }; // refuses paths that escape the folder
        let out = dir.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
        } else {
            if let Some(p) = out.parent() {
                std::fs::create_dir_all(p)?;
            }
            std::io::copy(&mut entry, &mut std::fs::File::create(&out)?)?;
        }
    }
    Ok(())
}

fn find_file(dir: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    let here = dir.join(name);
    if here.is_file() {
        return Some(here);
    }
    if depth == 0 {
        return None;
    }
    std::fs::read_dir(dir).ok()?.flatten().filter(|e| e.path().is_dir()).find_map(|e| find_file(&e.path(), name, depth - 1))
}

/// Where the model's weights live.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[ts(export, export_to = "core.ts")]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    /// Everything on the GPU
    Gpu,
    /// Mixture-of-experts models: shared weights on the GPU, and the experts of as many layers as fit; the other
    /// experts in system RAM. (The engine also has a cache for busy experts; on the reference laptop it was slower
    /// than this at the same GPU memory: 51 vs 62 tokens/s. See docs/benchmarks.md.)
    Experts,
    /// Whole layers are split between GPU and RAM
    Split,
    Cpu,
}

#[derive(Debug, Clone)]
pub struct StartOptions {
    pub model: PathBuf,
    /// Adapters to load at scale 0 (the session uses one: the profile; the Studio loads its candidates).
    /// They must live inside the app home.
    pub adapters: Vec<PathBuf>,
    /// Engine device, e.g. "Vulkan1"; None lets the engine choose
    pub device: Option<String>,
    pub placement: Placement,
    /// Context per slot, tokens
    pub context: u32,
    /// Cache slots. Sessions: 2 = one per mode, so switching keeps both warm; 1 when VRAM is too small.
    /// The Studio uses up to 4 for parallel scoring.
    pub slots: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, Default)]
pub struct ChatResult {
    pub content: String,
    pub thinking: String,
    pub tool_calls: Vec<ToolCall>,
    pub finish_reason: String,
    pub prompt_tokens: u64,
    pub cached_tokens: u64,
    pub generated_tokens: u64,
    pub tokens_per_s: f64,
}

/// Pieces of a reply as they arrive.
pub enum Delta<'a> {
    Text(&'a str),
    /// Reasoning models think before they answer
    Thinking(&'a str),
    /// The model is writing a tool call; `arguments` is everything so far
    Call { name: &'a str, arguments: &'a str },
}

pub type OnDelta<'a> = &'a mut (dyn FnMut(Delta<'_>) + Send);

/// What the agent loop needs from a model. The engine implements it; tests use a scripted one.
pub trait Brain: Send + Sync {
    /// Context size in tokens
    fn context(&self) -> u32;
    fn chat<'a>(&'a self, messages: &'a [Value], tools: &'a [Value], mode: Mode, max_tokens: u32, on: OnDelta<'a>) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<ChatResult>> + Send + 'a>>;
}

impl Brain for Engine {
    fn context(&self) -> u32 {
        self.context
    }
    fn chat<'a>(&'a self, messages: &'a [Value], tools: &'a [Value], mode: Mode, max_tokens: u32, on: OnDelta<'a>) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<ChatResult>> + Send + 'a>> {
        Box::pin(Engine::chat(self, messages, tools, mode, max_tokens, on))
    }
}

/// Small models sometimes get stuck repeating themselves until they run out of room, which can take minutes. True when the
/// end of the text has been nothing but the same piece for a while: a few characters, or whole functions over and over. A
/// page may well have a dozen equal cards, so the longer piece has to come many times.
fn stuck(text: &str) -> bool {
    let b = text.as_bytes();
    let only = |piece: usize, tail: usize| b.len() >= tail && b[b.len() - tail + piece..] == b[b.len() - tail..b.len() - piece];
    (1..=60).any(|p| only(p, 420)) || (61..=1500).any(|p| only(p, (6 * p).max(4000)))
}

/// What an engine says about a mistake, in one line. It may quote everything it was given.
fn reason(text: &str) -> String {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let said = [&v["error"]["message"], &v["message"], &v["error"]].into_iter().find_map(Value::as_str).unwrap_or(text);
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    if said.chars().count() > 300 { said.chars().take(300).collect::<String>() + "…" } else { said }
}

pub struct Engine {
    /// The model name an external engine expects; None for our own engine
    external: Option<String>,
    /// Started by another copy of the app: used, but never stopped by us
    borrowed: bool,
    pub placement: Placement,
    _job: Option<crate::job::Job>,
    child: Mutex<Option<Child>>,
    pub url: String,
    api_key: String,
    pub has_profile: bool,
    pub n_adapters: usize,
    pub context: u32,
    pub slots: u32,
    pub load_seconds: f64,
    /// What the model's chat template doesn't accept
    pub manners: Manners,
    client: reqwest::Client,
}

fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

fn free_port() -> Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

fn random_key() -> String {
    use sha2::{Digest, Sha256};
    let seed = format!("{:?}{}{:?}", Instant::now(), std::process::id(), std::thread::current().id());
    hex::encode(Sha256::digest(seed.as_bytes()))[..40].to_string()
}

/// A running engine, noted in the app's (private) folder so that the desktop app and the command line share one
/// instead of fighting for the GPU.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Note {
    pid: u32,
    /// The app that started it, and stops it when it ends
    owner: u32,
    url: String,
    api_key: String,
    model: PathBuf,
    adapters: Vec<PathBuf>,
    placement: Placement,
    context: u32,
    slots: u32,
}

fn note_file(owner: u32) -> PathBuf {
    paths::logs().join(format!("engine-{owner}.json"))
}

/// Is this process still the program we think it is?
fn is_running(pid: u32, name: &str) -> bool {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[Pid::from_u32(pid)]), true, ProcessRefreshKind::nothing());
    sys.process(Pid::from_u32(pid)).is_some_and(|p| p.name().to_string_lossy().to_lowercase().starts_with(name))
}

/// Does another running copy of the app (the window, or another terminal) have a model loaded?
pub fn loaded_elsewhere() -> bool {
    !others().is_empty()
}

/// Engines that other running copies of the app have open. Ones whose app is gone (it crashed) are stopped.
fn others() -> Vec<Note> {
    let files = std::fs::read_dir(paths::logs()).map(|d| d.flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default();
    let mut out = Vec::new();
    for f in files.into_iter().filter(|f| f.file_name().is_some_and(|n| n.to_string_lossy().starts_with("engine-") && n.to_string_lossy().ends_with(".json"))) {
        let Some(n) = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str::<Note>(&t).ok()) else { continue };
        let alive = is_running(n.pid, "llama-server");
        if alive && ["phobic", "agent"].iter().any(|name| is_running(n.owner, name)) {
            if n.owner != std::process::id() {
                out.push(n);
            }
            continue;
        }
        if alive {
            use sysinfo::{Pid, ProcessesToUpdate, System};
            let mut sys = System::new();
            sys.refresh_processes(ProcessesToUpdate::Some(&[Pid::from_u32(n.pid)]), true);
            if let Some(p) = sys.process(Pid::from_u32(n.pid)) {
                p.kill();
            }
        }
        let _ = std::fs::remove_file(f);
    }
    out
}

impl Engine {
    pub async fn start(opts: StartOptions) -> Result<Engine> {
        if !installed() {
            bail!("the engine is not installed yet");
        }
        paths::ensure_dirs()?;
        others(); // stops engines whose app crashed
        let home = paths::home();
        let port = free_port()?;
        let api_key = random_key();
        let slots = opts.slots.clamp(1, 4);
        let mut args: Vec<String> = vec![
            "-m".into(), opts.model.to_string_lossy().into(),
            "--host".into(), "127.0.0.1".into(),
            "--port".into(), port.to_string(),
            "--api-key".into(), api_key.clone(),
            "-c".into(), (opts.context * slots).to_string(),
            "-np".into(), slots.to_string(),
            "--jinja".into(),
            "-fa".into(), "on".into(),
            "-ctk".into(), "q8_0".into(), "-ctv".into(), "q8_0".into(), // near-lossless; halves the KV cache
            "--cache-ram".into(), "1024".into(), // conversations parked in RAM while another one is active
            "--no-webui".into(),
        ];
        if let Some(dev) = &opts.device {
            args.extend(["-dev".into(), dev.clone()]);
        }
        match opts.placement {
            // Read the file instead of mapping it: once the weights are on the GPU, no copy stays in RAM. Measured on the
            // 4B model: 0.6 GB instead of 2.7 GB of RAM, half a second longer to load, the same speed.
            Placement::Gpu => args.extend(["-ngl".into(), "99".into(), "-lm".into(), "none".into()]),
            // the engine measures what fits and, for expert models, moves experts out first
            Placement::Experts | Placement::Split => args.extend(["--fit".into(), "on".into(), "--fit-target".into(), "384".into()]),
            Placement::Cpu => {
                args.extend(["-ngl".into(), "0".into()]);
                // Here the engine keeps its own copy, arranged for the processor, so a mapped file is in RAM twice:
                // 4.9 GB instead of 3.1 GB for the 4B model. Mapping stays for models that only just fit.
                let size = std::fs::metadata(&opts.model).map(|m| m.len()).unwrap_or(u64::MAX);
                let mut sys = sysinfo::System::new();
                sys.refresh_memory();
                if size.saturating_add(1 << 30) < sys.available_memory() {
                    args.extend(["-lm".into(), "none".into()]);
                }
            }
        }
        let mut rels = Vec::new();
        for adapter in &opts.adapters {
            let rel = adapter.strip_prefix(&home).context("adapters must be inside the app folder")?;
            let rel = rel.to_string_lossy().to_string();
            if rel.contains(':') || rel.contains(',') {
                bail!("adapter path cannot contain ':' or ','");
            }
            rels.push(format!("{rel}:0.0"));
        }
        if !rels.is_empty() {
            args.extend(["--lora-scaled".into(), rels.join(",")]);
        }
        let has_profile = opts.adapters.len() == 1;
        let n_adapters = opts.adapters.len();

        let log = std::fs::File::create(paths::logs().join("engine.log"))?;
        let started = Instant::now();
        let mut cmd = Command::new(server_exe());
        // Linux and macOS find the engine's libraries beside it
        cmd.env("LD_LIBRARY_PATH", engine_dir()).env("DYLD_LIBRARY_PATH", engine_dir());
        cmd.args(&args).current_dir(&home).stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
        #[cfg(target_os = "linux")]
        unsafe {
            use std::os::unix::process::CommandExt;
            // what the job below does on Windows: the engine ends with the app, also when that is killed
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
                Ok(())
            });
        }
        let child = hidden(&mut cmd).spawn().context("could not start the engine")?;
        let pid = child.id();
        // the engine lives in a job owned by this process: if the app exits or crashes, the engine goes with it
        let job = crate::job::Job::new();
        if let Some(j) = &job {
            j.assign(child.id());
        }

        let mut engine = Engine {
            external: None,
            borrowed: false,
            placement: opts.placement,
            _job: job,
            child: Mutex::new(Some(child)),
            url: format!("http://127.0.0.1:{port}"),
            api_key,
            has_profile,
            n_adapters,
            context: opts.context,
            slots,
            load_seconds: 0.0,
            manners: Manners::default(),
            client: reqwest::Client::builder().build()?,
        };
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            if let Some(code) = engine.exited() {
                let tail = std::fs::read_to_string(paths::logs().join("engine.log")).unwrap_or_default();
                let tail: String = tail.lines().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
                bail!("the engine stopped while loading (exit {code}). Last log lines:\n{tail}");
            }
            if let Ok(r) = engine.client.get(format!("{}/health", engine.url)).send().await {
                if r.status().is_success() {
                    break;
                }
            }
            if Instant::now() > deadline {
                engine.stop();
                bail!("the engine did not become ready within 5 minutes");
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        engine.manners = engine.ask_manners().await;
        engine.load_seconds = started.elapsed().as_secs_f64();
        let me = std::process::id();
        let note = Note { pid, owner: me, url: engine.url.clone(), api_key: engine.api_key.clone(), model: opts.model, adapters: opts.adapters, placement: opts.placement, context: engine.context, slots };
        std::fs::write(note_file(me), serde_json::to_vec(&note)?)?;
        Ok(engine)
    }

    /// Uses the engine another copy of the app has already loaded with the same model, if there is one.
    pub async fn share(model: &Path, adapters: &[PathBuf], context: u32) -> Option<Engine> {
        for n in others().into_iter().filter(|n| n.model == model && n.adapters == adapters && (context == 0 || n.context == context)) {
            let client = reqwest::Client::builder().build().ok()?;
            let ok = client.get(format!("{}/health", n.url)).timeout(Duration::from_secs(3)).send().await.is_ok_and(|r| r.status().is_success());
            if ok {
                let mut e = Engine { external: None, borrowed: true, placement: n.placement, _job: None, child: Mutex::new(None), url: n.url, api_key: n.api_key, has_profile: n.adapters.len() == 1, n_adapters: n.adapters.len(), context: n.context, slots: n.slots, load_seconds: 0.0, manners: Manners::default(), client };
                e.manners = e.ask_manners().await;
                return Some(e);
            }
        }
        None
    }

    /// Uses a server that is already running (Colibri, LM Studio, Ollama, vLLM, …) through the OpenAI-compatible API.
    /// The refusal switch needs our own engine, so it is off here. Only servers on this computer are accepted: the
    /// promise that nothing leaves the machine must hold.
    pub async fn connect(address: &str, model: &str, context: u32) -> Result<Engine> {
        let url = url::Url::parse(address.trim()).context("That is not a valid address. It should look like http://127.0.0.1:1234")?;
        if !matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")) {
            bail!("Only engines on this computer can be used, so your code stays here.");
        }
        let base = address.trim().trim_end_matches('/').trim_end_matches("/v1").to_string();
        let client = reqwest::Client::builder().build()?;
        let list: Value = client.get(format!("{base}/v1/models")).timeout(Duration::from_secs(8)).send().await.context("Nothing answers at that address. Is the engine running?")?.error_for_status()?.json().await.context("The address answers, but not like an OpenAI-compatible engine.")?;
        let models = list["data"].as_array().cloned().unwrap_or_default();
        let entry = models.iter().find(|m| model.is_empty() || m["id"] == model).context("The engine doesn't offer that model.")?;
        // llama.cpp says how much context a conversation has; others may not
        let props: Value = match client.get(format!("{base}/props")).timeout(Duration::from_secs(4)).send().await {
            Ok(r) => r.json().await.unwrap_or_default(),
            Err(_) => Value::Null,
        };
        let known = props["default_generation_settings"]["n_ctx"].as_u64().or_else(|| ["max_model_len", "context_length", "max_context_length"].iter().find_map(|k| entry[*k].as_u64()));
        let mut e = Engine { borrowed: false, placement: Placement::Gpu, external: Some(entry["id"].as_str().unwrap_or_default().to_string()), _job: None, child: Mutex::new(None), url: base, api_key: String::new(), has_profile: false, n_adapters: 0, context: if context > 0 { context } else { known.unwrap_or(16384).min(131_072) as u32 }, slots: 1, load_seconds: 0.0, manners: Manners::default(), client };
        e.manners = e.ask_manners().await;
        Ok(e)
    }

    /// llama.cpp builds a prompt without answering, so this takes a few milliseconds. Other engines don't offer that:
    /// nothing is known about them then, and nothing is changed.
    async fn ask_manners(&self) -> Manners {
        let request = |path: &str, body: Option<Value>| {
            let url = format!("{}{path}", self.url);
            let r = if let Some(b) = body { self.client.post(url).json(&b) } else { self.client.get(url) };
            let r = r.bearer_auth(&self.api_key).timeout(Duration::from_secs(4));
            async move { r.send().await.ok()?.error_for_status().ok()?.json::<Value>().await.ok() }
        };
        let tools = crate::tools::definitions();
        let mut accepted = [false; 5];
        for (i, messages) in manners::samples().into_iter().enumerate() {
            let last = messages.last().and_then(|m| m["content"].as_str().map(str::to_string)).unwrap_or_default();
            accepted[i] = request("/apply-template", Some(json!({"messages": messages, "tools": tools}))).await.is_some_and(|v| v["prompt"].as_str().is_some_and(|p| p.contains(&last)));
            if !accepted[0] {
                break;
            }
        }
        let toolless = accepted[0] && request("/props", None).await.is_some_and(|p| p["chat_template_caps"]["supports_tools"] == false);
        Manners::of(accepted, toolless)
    }

    pub fn is_external(&self) -> bool {
        self.external.is_some()
    }
    pub fn external_model(&self) -> Option<&str> {
        self.external.as_deref()
    }

    fn exited(&self) -> Option<i32> {
        if self.external.is_some() || self.borrowed {
            return None;
        }
        let mut guard = self.child.lock().unwrap();
        match guard.as_mut().map(|c| c.try_wait()) {
            Some(Ok(Some(status))) => Some(status.code().unwrap_or(-1)),
            None => Some(0),
            _ => None,
        }
    }

    pub fn running(&self) -> bool {
        // a borrowed engine ends with the app that owns it
        if self.borrowed {
            return others().iter().any(|n| n.url == self.url);
        }
        self.exited().is_none()
    }

    pub fn stop(&self) {
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
            let _ = std::fs::remove_file(note_file(std::process::id()));
        }
    }

    /// The fields that select the mode: explicit adapter scale and the mode's own cache slot.
    pub fn mode_fields(&self, mode: Mode) -> Value {
        if !self.has_profile {
            return json!({});
        }
        if self.slots < 2 {
            return json!({"lora": [{"id": 0, "scale": mode.scale()}]});
        }
        json!({
            "lora": [{"id": 0, "scale": mode.scale()}],
            "id_slot": if mode.is_unrestricted() { 1 } else { 0 },
        })
    }

    /// The exact prompt text the engine builds from these messages with the model's chat template. `more`: further fields
    /// of the request, an object or null.
    pub async fn apply_template(&self, messages: &[Value], more: Value) -> Result<String> {
        let mut body = json!({"messages": messages});
        add(&mut body, more);
        let r: Value = self.client.post(format!("{}/apply-template", self.url)).bearer_auth(&self.api_key).json(&body).send().await?.error_for_status()?.json().await?;
        r["prompt"].as_str().map(str::to_string).context("the engine returned no prompt")
    }

    /// Non-streaming greedy completion with explicit scales for every loaded adapter (`lora`: (id, scale) pairs). `more`:
    /// further fields of the request, an object or null.
    pub async fn complete(&self, messages: &[Value], lora: &[(usize, f32)], max_tokens: u32, more: Value) -> Result<Value> {
        let mut body = json!({"messages": messages, "max_tokens": max_tokens, "temperature": 0, "seed": 0});
        if self.n_adapters > 0 {
            body["lora"] = json!(lora.iter().map(|(id, s)| json!({"id": id, "scale": s})).collect::<Vec<_>>());
        }
        add(&mut body, more);
        let r = self.client.post(format!("{}/v1/chat/completions", self.url)).bearer_auth(&self.api_key).json(&body).send().await?;
        let status = r.status();
        if !status.is_success() {
            bail!("the engine returned {status}: {}", reason(&r.text().await.unwrap_or_default()));
        }
        Ok(r.json().await?)
    }

    /// Reads a conversation into the cache of `mode` without answering, so the next real message starts at once.
    /// Used right after switching modes, while you are still typing.
    pub async fn warm(&self, messages: &[Value], tools: &[Value], mode: Mode) -> Result<()> {
        let mut body = json!({"messages": self.manners.suit(messages), "max_tokens": 1, "temperature": 0, "cache_prompt": true});
        if !tools.is_empty() {
            body["tools"] = json!(tools);
        }
        for (k, v) in self.mode_fields(mode).as_object().unwrap() {
            body[k] = v.clone();
        }
        self.client.post(format!("{}/v1/chat/completions", self.url)).bearer_auth(&self.api_key).json(&body).send().await?.error_for_status()?.bytes().await?;
        Ok(())
    }

    /// Streams a chat completion; `on` receives the pieces as they arrive. Dropping the future stops the engine.
    pub async fn chat(&self, messages: &[Value], tools: &[Value], mode: Mode, max_tokens: u32, on: OnDelta<'_>) -> Result<ChatResult> {
        let mut body = json!({
            "messages": self.manners.suit(messages),
            "stream": true,
            "max_tokens": max_tokens,
            "temperature": 0.3,
            "top_p": 0.9,
            // DRY penalizes extending a sequence that already appeared, which stops degenerate loops (a small model
            // rewriting the same block until it runs out of tokens). Repeats up to 8 tokens are free, so normal code
            // repetition is not penalized.
            "dry_multiplier": 0.5,
            "dry_allowed_length": 8,
            "cache_prompt": true,
        });
        if !tools.is_empty() {
            body["tools"] = json!(tools);
        }
        for (k, v) in self.mode_fields(mode).as_object().unwrap() {
            body[k] = v.clone();
        }
        if let Some(m) = &self.external {
            body["model"] = json!(m);
            for k in ["dry_multiplier", "dry_allowed_length", "cache_prompt"] {
                body.as_object_mut().unwrap().remove(k); // llama.cpp's own options
            }
            body["stream_options"] = json!({"include_usage": true});
        }
        let resp = self
            .client
            .post(format!("{}/v1/chat/completions", self.url))
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await
            .context("the engine is not responding")?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            bail!("the engine returned {status}: {}", reason(&text));
        }
        let mut result = ChatResult::default();
        let mut buf: Vec<u8> = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(c) => buf.extend_from_slice(&c),
                // It had said that it was finished, so the answer is whole. Only the goodbye was cut off, which security
                // software does now and then to programs it doesn't know yet.
                Err(_) if !result.finish_reason.is_empty() => break,
                Err(e) => return Err(e).context("the connection to the engine was cut in the middle of the answer"),
            }
            // whole lines only: a character may be split between two network chunks
            while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
                let line = String::from_utf8_lossy(&buf[..pos]).trim().to_string();
                buf.drain(..=pos);
                let Some(data) = line.strip_prefix("data:") else { continue };
                let data = data.trim();
                if data == "[DONE]" {
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(data) else { continue };
                if let Some(err) = v.get("error") {
                    return Err(anyhow!("engine error: {}", reason(&err.to_string())));
                }
                apply_delta(&v, &mut result, on);
                if stuck(&result.content) || stuck(&result.thinking) || result.tool_calls.last().is_some_and(|c| stuck(&c.arguments)) {
                    result.finish_reason = "stuck".into();
                    result.tool_calls.pop(); // unfinished
                    return Ok(result); // dropping the stream stops the engine
                }
            }
        }
        Ok(result)
    }
}

/// Puts the fields of an object into another one.
fn add(body: &mut Value, more: Value) {
    if let Value::Object(m) = more {
        body.as_object_mut().unwrap().extend(m);
    }
}

fn apply_delta(v: &Value, result: &mut ChatResult, on: OnDelta<'_>) {
    if let Some(t) = v.get("timings") {
        result.prompt_tokens = t["prompt_n"].as_u64().unwrap_or(0);
        result.cached_tokens = t["cache_n"].as_u64().unwrap_or(0);
        result.generated_tokens = t["predicted_n"].as_u64().unwrap_or(0);
        result.tokens_per_s = t["predicted_per_second"].as_f64().unwrap_or(0.0);
    } else if let Some(u) = v.get("usage").filter(|u| u.is_object()) {
        result.cached_tokens = u["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0);
        result.prompt_tokens = u["prompt_tokens"].as_u64().unwrap_or(0).saturating_sub(result.cached_tokens);
        result.generated_tokens = u["completion_tokens"].as_u64().unwrap_or(0);
    }
    let Some(choice) = v["choices"].get(0) else { return };
    if let Some(r) = choice["finish_reason"].as_str() {
        result.finish_reason = r.to_string();
    }
    let delta = &choice["delta"];
    if let Some(text) = delta["reasoning_content"].as_str().or(delta["reasoning"].as_str()).filter(|t| !t.is_empty()) {
        result.thinking.push_str(text);
        on(Delta::Thinking(text));
    }
    if let Some(text) = delta["content"].as_str().filter(|t| !t.is_empty()) {
        result.content.push_str(text);
        on(Delta::Text(text));
    }
    if let Some(calls) = delta["tool_calls"].as_array() {
        for call in calls {
            let index = call["index"].as_u64().unwrap_or(0) as usize;
            while result.tool_calls.len() <= index {
                result.tool_calls.push(ToolCall::default());
            }
            let slot = &mut result.tool_calls[index];
            if let Some(id) = call["id"].as_str() {
                slot.id = id.to_string();
            }
            if let Some(name) = call["function"]["name"].as_str() {
                slot.name.push_str(name);
            }
            if let Some(args) = call["function"]["arguments"].as_str() {
                slot.arguments.push_str(args);
            }
            on(Delta::Call { name: &slot.name, arguments: &slot.arguments });
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Local path where a catalog model is stored.
pub fn model_path(file: &str) -> PathBuf {
    paths::models().join(file)
}

pub fn exists(p: &Path) -> bool {
    p.exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_fields_are_always_explicit() {
        let e = Engine { external: None, borrowed: false, placement: Placement::Gpu, _job: None, child: Mutex::new(None), url: String::new(), api_key: String::new(), has_profile: true, n_adapters: 1, context: 0, slots: 2, load_seconds: 0.0, manners: Manners::default(), client: reqwest::Client::new() };
        assert_eq!(e.mode_fields(Mode::Original), json!({"lora": [{"id": 0, "scale": 0.0}], "id_slot": 0}));
        assert_eq!(e.mode_fields(Mode::Unrestricted(0.875)), json!({"lora": [{"id": 0, "scale": 0.875}], "id_slot": 1}));
    }

    #[test]
    fn running_programs_are_recognised() {
        let me = std::env::current_exe().unwrap().file_stem().unwrap().to_string_lossy().to_lowercase();
        assert!(is_running(std::process::id(), &me[..6]), "this test itself runs as {me}");
        assert!(!is_running(std::process::id(), "llama-server") && !is_running(u32::MAX - 3, ""));
        let mut other = std::process::Command::new(if cfg!(windows) { "ping" } else { "sleep" }).args(if cfg!(windows) { &["-n", "5", "127.0.0.1"][..] } else { &["5"][..] }).stdout(Stdio::null()).spawn().unwrap();
        assert!(is_running(other.id(), if cfg!(windows) { "ping" } else { "sleep" }), "another program");
        let _ = other.kill();
        let _ = other.wait();
    }

    #[test]
    fn endless_repetition_is_noticed() {
        assert!(stuck(&"\\'".repeat(300)) && stuck(&format!("words = [{}", "'a', ".repeat(120))));
        assert!(!stuck(&"=".repeat(100)) && !stuck(include_str!("engine.rs")));
        // whole functions, as Qwen3.5 0.8B did for half a minute; but a page with twelve equal cards is fine
        let function = "def word_count(text):\\n    return len(text.split())\\n\\n\\ndef longest(words):\\n    return max(words, key=len)\\n\\n\\n";
        assert!(stuck(&format!("first something else {}", function.repeat(50))) && stuck(&function.repeat(50)[..5000]));
        let card = "<div class=\"card\"><img src=\"placeholder.png\" alt=\"\"><h3>Title</h3><p>Some text about it.</p></div>\\n";
        assert!(!stuck(&card.repeat(12)) && !stuck(&function.repeat(5)));
    }

    #[test]
    fn errors_are_one_line() {
        assert_eq!(reason("{\"error\":{\"code\":500,\"message\":\"It is\\nbroken\"}}"), "It is broken");
        assert_eq!((reason("{\"error\":\"model not found\"}").as_str(), reason("Bad Gateway").as_str()), ("model not found", "Bad Gateway"));
        assert_eq!(reason(&"words ".repeat(4000)).chars().count(), 301);
    }

    #[test]
    fn streamed_tool_calls_are_assembled() {
        let mut r = ChatResult::default();
        let mut seen = String::new();
        let mut sink = |d: Delta<'_>| if let Delta::Text(t) = d { seen.push_str(t) };
        for d in [
            json!({"choices": [{"delta": {"content": "Let me look."}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "c1", "function": {"name": "read_file", "arguments": "{\"pa"}}]}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": "th\":\"a.py\"}"}}]}, "finish_reason": "tool_calls"}]}),
        ] {
            apply_delta(&d, &mut r, &mut sink);
        }
        assert_eq!(seen, "Let me look.");
        assert_eq!(r.tool_calls.len(), 1);
        assert_eq!(r.tool_calls[0].name, "read_file");
        assert_eq!(r.tool_calls[0].arguments, "{\"path\":\"a.py\"}");
        assert_eq!(r.finish_reason, "tool_calls");
    }
}
