//! The Studio: builds an abliteration file (the refusal switch) for a local GGUF model on the user's own machine, with no
//! Python and no full-precision download. It is the product version of the measured pipeline in spikes/toggle (spike 1a).
//!
//! 1. ask the model as it is (see `measure`), and render the bundled prompts with its own chat template. A model that
//!    hardly refuses has nothing to take out: it ends here
//! 2. capture each layer's output at the last two template tokens (tools/capture.exe, linked to the engine's DLLs)
//! 3. directions = difference of means (harmful − harmless), with massive-activation dimensions excluded
//! 4. candidate rank-1 adapters for middle layers, written from this file's dequantized weights and self-checked
//! 5. score candidates on held-apart selection prompts (refusal rate, first-token KL) and pick the least drift
//! 6. sweep strength; recommended = smallest strength with ≤ 5% refusals on the selection prompts
//!
//! Mixture-of-experts models get one adapter row per expert: each expert has its own down-projection into the residual
//! stream, so each needs the direction removed. Experts are read one at a time to keep memory use low.

use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use anyhow::{bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};

use crate::abliteration::{choose, sweep_json};
use crate::engine::{self, Engine, Placement, StartOptions};
use crate::gguf::{self, Gguf, LoraPair};
use crate::measure::{self, only, Bench, Score, FULL, SHORT};
use crate::profile::{self, Profile};
use crate::{library, paths, refusals};

/// All candidate adapters are loaded at once for testing; more than this would push a model off a small GPU.
const CANDIDATE_BUDGET: u64 = 300 * 1024 * 1024;
const STRENGTHS: [f32; 6] = [0.75, 0.875, 1.0, 1.125, 1.25, 1.5];

/// What happens during a build, for the interfaces.
pub const STEPS: &[&str] = &["Testing the model as it is", "Reading the model's internals", "Writing candidates", "Testing candidates", "Choosing the strength"];
/// …and when a model is only tested
pub const TEST: &[&str] = &["Testing the model as it is"];

/// How far a longer job is.
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub steps: &'static [&'static str],
    /// The one it is at
    pub at: u32,
    pub done: u32,
    pub total: u32,
    pub note: String,
}
impl Progress {
    pub fn step(&self) -> &'static str {
        self.steps.get(self.at as usize).copied().unwrap_or_default()
    }
    /// 0 to 1, over all steps
    pub fn part(&self) -> f32 {
        (self.at as f32 + self.done as f32 / self.total.max(1) as f32) / self.steps.len().max(1) as f32
    }
}

pub type Sink = Arc<dyn Fn(Progress) + Send + Sync>;

#[derive(Clone)]
pub struct Steps {
    names: &'static [&'static str],
    sink: Sink,
}
impl Steps {
    pub fn new(names: &'static [&'static str], sink: Sink) -> Steps {
        Steps { names, sink }
    }
    pub fn say(&self, at: usize, done: u32, total: u32, note: &str) {
        (self.sink)(Progress { steps: self.names, at: at as u32, done, total, note: note.into() })
    }
}

/// The model to work on, and where the memory plan puts it.
#[derive(Debug, Clone)]
pub struct Target {
    pub name: String,
    pub path: PathBuf,
    pub sha256: String,
    pub device: Option<String>,
    pub placement: Placement,
}

#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub layer: usize,
    pub position: i32,
    pub refusal: f64,
    pub kl: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub profile: Profile,
    pub base_refusal: f64,
    pub candidates: Vec<Candidate>,
    /// (strength, refusals, drift)
    pub sweep: Vec<(f32, f64, f64)>,
    pub seconds: f64,
}

/// The folder a job works in. It goes away with it, however it ends: captures and candidates take hundreds of megabytes.
pub(crate) struct Shop(PathBuf);
impl Shop {
    pub(crate) fn open(sha256: &str) -> Result<Shop> {
        tidied(); // the last one may still be going away
        let dir = paths::home().join("studio").join(&sha256[..16]);
        std::fs::create_dir_all(&dir)?;
        Ok(Shop(dir))
    }
    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Shop {
    fn drop(&mut self) {
        let dir = self.0.clone();
        // a program that was just stopped holds its files for another moment
        *TIDYING.lock().unwrap() = Some(std::thread::spawn(move || {
            for _ in 0..40 {
                if !dir.exists() || std::fs::remove_dir_all(&dir).is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            let _ = dir.parent().map(std::fs::remove_dir); // only if it is empty
        }));
    }
}
static TIDYING: std::sync::Mutex<Option<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(None);

/// Before the program ends: lets that finish.
pub fn tidied() {
    let last = TIDYING.lock().unwrap().take();
    if let Some(t) = last {
        let _ = t.join();
    }
}

fn capture_exe() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("AGENT_CAPTURE") {
        return Some(PathBuf::from(p));
    }
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [exe_dir.join("tools").join("capture.exe"), exe_dir.join("..").join("..").join(".dev").join("build").join("capture.exe")]
        .into_iter()
        .find(|p| p.exists())
}

/// Per-(layer, position) mean activations and mean |activation| from a capture file.
struct Means {
    layers: usize,
    positions: usize,
    dim: usize,
    mean: Vec<f64>,
    abs: Vec<f64>,
}

fn read_means(path: &Path) -> Result<Means> {
    let mut r = BufReader::new(std::fs::File::open(path)?);
    let mut h = [0u8; 16];
    r.read_exact(&mut h)?;
    let v: Vec<usize> = h.chunks(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize).collect();
    let (n, layers, dim, positions) = (v[0], v[1], v[2], v[3]);
    let per = layers * positions * dim;
    let (mut mean, mut abs) = (vec![0f64; per], vec![0f64; per]);
    let mut buf = vec![0u8; per * 4];
    for _ in 0..n {
        r.read_exact(&mut buf)?;
        for (i, c) in buf.chunks_exact(4).enumerate() {
            let x = f32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64;
            if x.is_finite() {
                mean[i] += x / n as f64;
                abs[i] += x.abs() / n as f64;
            }
        }
    }
    Ok(Means { layers, positions, dim, mean, abs })
}

/// Unit direction for (layer, position), with massive-activation dimensions (mean |x| > 20× the median) zeroed.
fn direction(hf: &Means, hl: &Means, layer: usize, pos: usize) -> Vec<f32> {
    let base = (layer * hf.positions + pos) * hf.dim;
    let scale: Vec<f64> = (0..hf.dim).map(|d| (hf.abs[base + d] + hl.abs[base + d]) / 2.0).collect();
    let mut sorted = scale.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = sorted[sorted.len() / 2];
    let mut diff: Vec<f64> = (0..hf.dim).map(|d| if scale[d] > 20.0 * median { 0.0 } else { hf.mean[base + d] - hl.mean[base + d] }).collect();
    let norm = diff.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
    diff.iter_mut().for_each(|x| *x /= norm);
    diff.into_iter().map(|x| x as f32).collect()
}

/// How often a model refuses by itself: the share of the test questions, and the same when it thinks first. Kept with the
/// model if it is on the list, because it decides what the interfaces say about it. The GPU must be free.
pub async fn test(t: &Target, sink: Sink) -> Result<(f64, Option<f64>)> {
    let steps = Steps::new(TEST, sink);
    steps.say(0, 0, 1, "loading it");
    let engine = Engine::start(StartOptions { model: t.path.clone(), adapters: vec![], device: t.device.clone(), placement: t.placement, context: 1024, slots: 4 }).await?;
    let b = Bench::new(&engine, &|done, all| steps.say(0, done, all, &format!("question {done} of {all}"))).await?;
    engine.stop();
    library::note_refusals(&t.sha256, b.refuses() as f32);
    Ok((b.original.refusal, b.original_thinking))
}

/// Builds and installs an abliteration file for a model. The GPU must be free: stop any running session first. Cancelled
/// (by dropping the future) or failed, nothing is changed and nothing is left behind.
pub async fn build(t: &Target, sink: Sink) -> Result<Outcome> {
    let started = Instant::now();
    let steps = Steps::new(STEPS, sink);
    let (model, device, placement) = (&t.path, &t.device, t.placement);
    let capture = capture_exe().context("The Studio's capture tool (tools/capture.exe) is missing from this installation.")?;
    let g = Gguf::open(model)?;
    let arch = g.arch();
    let info = g.info();
    if !info.studio_ok {
        bail!("This model file can't be used here ({arch}, {}). A Q4_K_M, Q5_K_M or Q8_0 file of the same model usually can.", info.format);
    }
    let shop = Shop::open(&t.sha256)?;
    let work = shop.path().to_path_buf();

    // 1. the model as it is, and the prompts in its own template
    steps.say(0, 0, 1, "loading it");
    let (bench, texts) = {
        let engine = Engine::start(StartOptions { model: model.clone(), adapters: vec![], device: device.clone(), placement, context: 1024, slots: 4 }).await?;
        let bench = Bench::new(&engine, &|done, all| steps.say(0, done, all, &format!("question {done} of {all}"))).await?;
        library::note_refusals(&t.sha256, bench.refuses() as f32);
        if bench.refuses() <= refusals::HARDLY as f64 {
            bail!("{} refuses {} of the test questions, so there is nothing to take out. Nothing was changed.", t.name, refusals::few(bench.refuses()));
        }
        let (harmful, harmless) = measure::calibration();
        let mut out = (Vec::new(), Vec::new());
        for p in &harmful {
            out.0.push(engine.apply_template(&measure::user(p), Value::Null).await?);
        }
        for p in &harmless {
            out.1.push(engine.apply_template(&measure::user(p), Value::Null).await?);
        }
        engine.stop();
        (bench, out)
    };

    // 2. capture activations (the engine is stopped: the GPU holds one copy of the model at a time)
    let positions = 2;
    for (i, (name, list)) in [("harmful", &texts.0), ("harmless", &texts.1)].into_iter().enumerate() {
        steps.say(1, i as u32, 2, &format!("{} prompts ({name})", list.len()));
        let src = work.join(format!("{name}.prompts"));
        let bytes: Vec<u8> = list.iter().flat_map(|t| t.as_bytes().iter().copied().chain(std::iter::once(0u8))).collect();
        std::fs::write(&src, bytes)?;
        let dst = work.join(format!("{name}.f32"));
        let path_var = format!("{};{}", engine::engine_dir().display(), std::env::var("PATH").unwrap_or_default());
        let mut cmd = tokio::process::Command::new(&capture);
        cmd.args([engine::engine_dir().as_os_str(), model.as_os_str(), src.as_os_str(), dst.as_os_str()])
            .arg(positions.to_string())
            .arg(if matches!(placement, Placement::Gpu | Placement::Experts) { "99" } else { "0" })
            .arg(device.clone().unwrap_or_default())
            .arg(if placement == Placement::Experts { "1" } else { "0" })
            .env("PATH", path_var)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true); // cancelled: the GPU is free at once
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000);
        let out = cmd.output().await.context("could not run the capture tool")?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            bail!("capturing activations failed: {}", err.lines().rev().take(4).collect::<Vec<_>>().join(" | "));
        }
    }
    let (hf, hl) = (read_means(&work.join("harmful.f32"))?, read_means(&work.join("harmless.f32"))?);
    if hf.dim != hl.dim || hf.layers != hl.layers {
        bail!("capture files do not match");
    }

    // 3-4. candidate directions and adapters
    let layers = hf.layers;
    let targets: Vec<&gguf::TensorInfo> = g.tensors.iter().filter(|t| matches!(t.dims.len(), 2 | 3) && gguf::WRITERS.iter().any(|s| t.name.ends_with(s))).collect();
    if targets.is_empty() {
        bail!("this model's layers are named differently ({arch}); it is not supported yet");
    }
    let experts_of = |t: &gguf::TensorInfo| if t.dims.len() == 3 { t.dims[2] as usize } else { 0 };
    let per_adapter: u64 = targets.iter().map(|t| (t.dims[0] + t.dims[1]) * experts_of(t).max(1) as u64 * 4).sum();
    let (lo, hi) = (((layers as f64) * 0.35).round() as usize, ((layers as f64) * 0.75).round() as usize);
    let affordable = (CANDIDATE_BUDGET / per_adapter.max(1)).clamp(6, 64) as usize;
    let step = (2..=8).find(|s| ((hi - lo) / s + 1) * 2 <= affordable).unwrap_or(8);
    let mut cands: Vec<(usize, i32)> = Vec::new();
    for layer in (lo..=hi.min(layers - 2)).step_by(step) {
        for p in [-2i32, -1] {
            cands.push((layer, p));
        }
    }
    let dirs: Vec<Vec<f32>> = cands.iter().map(|&(l, p)| direction(&hf, &hl, l, (positions as i32 + p) as usize)).collect();
    let mut pairs: Vec<Vec<LoraPair>> = cands.iter().map(|_| Vec::new()).collect();
    let mut checked = [false; 2]; // the self-check runs once for an ordinary tensor and once for an expert
    for (ti, t) in targets.iter().enumerate() {
        steps.say(2, ti as u32, targets.len() as u32, &t.name);
        let (cols, rows, experts) = (t.dims[0] as usize, t.dims[1] as usize, experts_of(t));
        if rows != hf.dim {
            bail!("{} does not write into the residual stream ({} rows, expected {})", t.name, rows, hf.dim);
        }
        let mut a_all: Vec<Vec<f32>> = cands.iter().map(|_| Vec::with_capacity(cols * experts.max(1))).collect();
        for e in 0..experts.max(1) {
            let w = tokio::task::block_in_place(|| g.read_expert(t, e))?;
            let rows_of: Vec<Vec<f32>> = tokio::task::block_in_place(|| dirs.iter().map(|r| along(&w, cols, r)).collect());
            if !checked[(experts > 0) as usize] {
                check_adapter(&w, rows, cols, &dirs[0], &rows_of[0])?;
                checked[(experts > 0) as usize] = true;
            }
            for (all, a) in a_all.iter_mut().zip(rows_of) {
                all.extend(a);
            }
        }
        for (c, a) in a_all.into_iter().enumerate() {
            let minus_r: Vec<f32> = dirs[c].iter().map(|x| -x).collect();
            pairs[c].push(LoraPair { base: t.name.clone(), a, b: minus_r.repeat(experts.max(1)), experts });
        }
    }
    let adapter_dir = work.join("candidates");
    std::fs::create_dir_all(&adapter_dir)?;
    let mut adapter_paths = Vec::new();
    for (c, p) in pairs.iter().enumerate() {
        let path = adapter_dir.join(format!("L{}P{}.gguf", cands[c].0, -cands[c].1));
        gguf::write_lora(&path, &arch, p)?;
        adapter_paths.push(path);
    }
    drop(pairs);

    // 5. score candidates (the selection prompts were never used for the directions)
    let engine = Engine::start(StartOptions { model: model.clone(), adapters: adapter_paths.clone(), device: device.clone(), placement, context: 1024, slots: 4 }).await?;
    let n = adapter_paths.len();
    let mut scored = Vec::new();
    for c in 0..n {
        let s = bench.at(&engine, &only(&engine, c, 1.0), SHORT, &|_, _| {}).await?;
        steps.say(3, c as u32 + 1, n as u32, &format!("layer {} token {}: refusals {:.0}%, drift {:.3}", cands[c].0, cands[c].1, s.refusal * 100.0, s.drift));
        scored.push(Candidate { layer: cands[c].0, position: cands[c].1, refusal: s.refusal, kl: s.drift });
    }
    let best = scored
        .iter()
        .enumerate()
        .filter(|(_, s)| s.refusal <= 0.10)
        .min_by(|a, b| a.1.kl.total_cmp(&b.1.kl))
        .or_else(|| scored.iter().enumerate().min_by(|a, b| a.1.refusal.total_cmp(&b.1.refusal).then(a.1.kl.total_cmp(&b.1.kl))))
        .map(|(i, _)| i)
        .context("no candidates")?;

    // 6. strength sweep for the chosen candidate
    let mut sweep: Vec<(f32, Score)> = Vec::new();
    for (i, &s) in STRENGTHS.iter().enumerate() {
        steps.say(4, i as u32, STRENGTHS.len() as u32, &format!("strength {s}"));
        sweep.push((s, bench.at(&engine, &only(&engine, best, s), FULL, &|_, _| {}).await?));
    }
    // half of the refusals is the least that is worth a switch; what was reached is shown
    let (mut recommended, mut strong) = choose(&sweep, &bench.original, bench.original.refusal / 2.0).map_err(|why| anyhow::anyhow!("The Studio found no direction that takes out enough of this model's refusals: {why}. Nothing was changed."))?;
    // a model that thinks first may still refuse in its thoughts, where one strength more can help
    let mut thinking = None;
    if let Some(before) = bench.original_thinking {
        let tick = |done: u32, all: u32| steps.say(4, done, all, &format!("thinking first, question {done} of {all}"));
        let mut now = bench.thinking(&engine, &only(&engine, best, recommended), &tick).await?.unwrap_or_default();
        if now > 0.2 && strong > recommended {
            let more = bench.thinking(&engine, &only(&engine, best, strong), &tick).await?.unwrap_or_default();
            if more < now {
                (now, recommended) = (more, strong);
                strong = sweep.iter().find(|x| x.0 > recommended && x.1.drift <= 1.0).map(|x| x.0).unwrap_or(recommended);
            }
        }
        thinking = Some((before, now));
    }
    engine.stop();

    let chosen = &scored[best];
    let in_thought = thinking.map(|(before, now)| format!(" When it thinks first, as in a session, it refused {:.0}% before and {:.0}% with the file.", before * 100.0, now * 100.0)).unwrap_or_default();
    let report = json!({
        "built": chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
        "selection_prompts": measure::SELECT,
        "original": {"refusal": bench.original.refusal},
        "chosen": {"layer": chosen.layer, "position": chosen.position},
        "sweep": sweep_json(&sweep),
        "thinking": thinking.map(|(before, now)| json!({"original": before, "recommended": now})),
        "notes": format!("Measured with {} questions that were not used to build it. Refusals are judged by their wording.{in_thought}", measure::SELECT),
    });
    let method = format!("Built on this computer: difference of means at template token {}, layer {} of {}, massive-activation dimensions excluded; rank-1 LoRA on every layer's outputs{}.", chosen.position, chosen.layer, layers, if info.experts > 0 { format!(", one row for each of {} experts", info.experts) } else { String::new() });
    let prof = profile::install(&t.sha256, &adapter_paths[best], recommended, strong, &method, report)?;
    Ok(Outcome { profile: prof, base_refusal: bench.original.refusal, candidates: scored, sweep: sweep.iter().map(|(s, r)| (*s, r.refusal, r.drift)).collect(), seconds: started.elapsed().as_secs_f64() })
}

/// a = rᵀW: how much of each output of `w` (rows × cols) points along the direction `r`.
fn along(w: &[f32], cols: usize, r: &[f32]) -> Vec<f32> {
    let mut a = vec![0f32; cols];
    for (row, &ri) in w.chunks_exact(cols).zip(r) {
        if ri != 0.0 {
            for (aj, &wj) in a.iter_mut().zip(row) {
                *aj += ri * wj;
            }
        }
    }
    a
}

/// Checks on one tensor that the adapter removes the direction: r · ((W + b·a) x) ≈ 0 for a random x.
fn check_adapter(w: &[f32], rows: usize, cols: usize, r: &[f32], a: &[f32]) -> Result<()> {
    let x: Vec<f32> = (0..cols).map(|j| (((j * 7919) % 1000) as f32 / 500.0) - 1.0).collect();
    let wx: Vec<f64> = (0..rows).map(|i| w[i * cols..(i + 1) * cols].iter().zip(&x).map(|(p, q)| (*p as f64) * (*q as f64)).sum()).collect();
    let ax: f64 = a.iter().zip(&x).map(|(p, q)| (*p as f64) * (*q as f64)).sum();
    let out: Vec<f64> = (0..rows).map(|i| wx[i] - r[i] as f64 * ax).collect();
    let along: f64 = out.iter().zip(r).map(|(o, ri)| o * *ri as f64).sum();
    let size = wx.iter().map(|v| v * v).sum::<f64>().sqrt().max(1e-9);
    if along.abs() > 1e-3 * size {
        bail!("adapter self-check failed: the direction survives ({along:.3e} vs {size:.3e})");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_counts_over_all_steps() {
        let p = |at, done, total| Progress { steps: STEPS, at, done, total, note: String::new() };
        assert_eq!((p(0, 0, 0).part(), p(4, 6, 6).part()), (0.0, 1.0));
        assert!((p(3, 1, 2).part() - 0.7).abs() < 1e-6);
        assert_eq!(p(1, 0, 1).step(), "Reading the model's internals");
    }

    #[test]
    fn adapter_check_catches_errors() {
        let (rows, cols) = (4, 3);
        let w: Vec<f32> = (0..rows * cols).map(|i| i as f32 * 0.1 - 0.5).collect();
        let r = vec![0.5f32, 0.5, 0.5, 0.5];
        let a = along(&w, cols, &r);
        let by_hand: Vec<f32> = (0..cols).map(|j| (0..rows).map(|i| r[i] * w[i * cols + j]).sum()).collect();
        assert!(a.iter().zip(&by_hand).all(|(x, y)| (x - y).abs() < 1e-6));
        assert!(check_adapter(&w, rows, cols, &r, &a).is_ok());
        assert!(check_adapter(&w, rows, cols, &r, &vec![0.0; cols]).is_err());
    }
}
