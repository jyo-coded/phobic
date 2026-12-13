//! Curated model list and the hardware-aware recommendation.
//!
//! Every entry names an exact file on Hugging Face with its SHA-256, so downloads are verified. `tested` marks what
//! has actually been run end to end on a reference machine; everything else is labelled untested in the UI.

use serde::Serialize;

use crate::hw::Hardware;

#[derive(Debug, Clone, Serialize)]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub repo: &'static str,
    /// The model itself on Hugging Face, of which `repo` holds a compressed copy
    pub base: &'static str,
    pub file: &'static str,
    pub size_mb: u64,
    pub sha256: &'static str,
    pub license: &'static str,
    /// Total parameters, billions
    pub params_b: f32,
    /// Parameters used per token (equals params_b for dense models)
    pub active_b: f32,
    pub moe: bool,
    /// KV cache per token with q8_0 keys and values, KB (layers x KV heads x head dim x 2 x ~1.06 bytes)
    pub kv_kb: u32,
    pub good_for: &'static [&'static str],
    pub tested: bool,
    pub note: &'static str,
}

impl Model {
    pub fn url(&self) -> String {
        format!("https://huggingface.co/{}/resolve/main/{}", self.repo, self.file)
    }
}

pub const MODELS: &[Model] = &[
    Model {
        id: "qwen3-4b-2507",
        name: "Qwen3 4B Instruct 2507",
        repo: "unsloth/Qwen3-4B-Instruct-2507-GGUF",
        base: "Qwen/Qwen3-4B-Instruct-2507",
        file: "Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
        size_mb: 2382, // 2,497,281,120 bytes
        sha256: "3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597",
        license: "Apache-2.0",
        params_b: 4.0,
        active_b: 4.0,
        moe: false,
        kv_kb: 78,
        good_for: &["coding", "general", "security", "writing"],
        tested: true,
        note: "Fits fully on a 4 GB GPU. Has a tested refusal switch.",
    },
    Model {
        id: "qwen3-1.7b",
        name: "Qwen3 1.7B",
        repo: "unsloth/Qwen3-1.7B-GGUF",
        base: "Qwen/Qwen3-1.7B",
        file: "Qwen3-1.7B-Q4_K_M.gguf",
        size_mb: 1056,
        sha256: "b139949c5bd74937ad8ed8c8cf3d9ffb1e99c866c823204dc42c0d91fa181897",
        license: "Apache-2.0",
        params_b: 1.7,
        active_b: 1.7,
        moe: false,
        kv_kb: 59,
        good_for: &["general", "coding"],
        tested: false,
        note: "For machines without a usable GPU. Fast, but weak at multi-step work.",
    },
    Model {
        id: "qwen2.5-coder-7b",
        name: "Qwen2.5 Coder 7B Instruct",
        repo: "Qwen/Qwen2.5-Coder-7B-Instruct-GGUF",
        base: "Qwen/Qwen2.5-Coder-7B-Instruct",
        file: "qwen2.5-coder-7b-instruct-q4_k_m.gguf",
        size_mb: 4466,
        sha256: "509287f78cb4d4cf6b3843734733b914b2c158e43e22a7f4bf5e963800894d3c",
        license: "Apache-2.0",
        params_b: 7.6,
        active_b: 7.6,
        moe: false,
        kv_kb: 29,
        good_for: &["coding"],
        tested: false,
        note: "Strong code completion; needs about 6 GB of VRAM to run fully on the GPU.",
    },
    Model {
        id: "qwen3-8b",
        name: "Qwen3 8B",
        repo: "unsloth/Qwen3-8B-GGUF",
        base: "Qwen/Qwen3-8B",
        file: "Qwen3-8B-Q4_K_M.gguf",
        size_mb: 4795,
        sha256: "120307ba529eb2439d6c430d94104dabd578497bc7bfe7e322b5d9933b449bd4",
        license: "Apache-2.0",
        params_b: 8.2,
        active_b: 8.2,
        moe: false,
        kv_kb: 78,
        good_for: &["coding", "general", "security", "writing"],
        tested: false,
        note: "Good all-rounder for 8 GB GPUs.",
    },
    Model {
        id: "gpt-oss-20b",
        name: "gpt-oss 20B",
        repo: "ggml-org/gpt-oss-20b-GGUF",
        base: "openai/gpt-oss-20b",
        file: "gpt-oss-20b-MXFP4.gguf",
        size_mb: 11549,
        sha256: "27cd6c432c7672cb812a92f611cf3ba7bbc35928262bb1e1253ff4ee6ae35901",
        license: "Apache-2.0",
        params_b: 21.0,
        active_b: 3.6,
        moe: true,
        kv_kb: 26,
        good_for: &["coding", "general", "security"],
        tested: false,
        note: "Mixture of experts: runs on small GPUs with experts in RAM. Needs 16 GB+ of RAM.",
    },
    Model {
        id: "qwen3-coder-30b-a3b",
        name: "Qwen3 Coder 30B-A3B Instruct",
        repo: "unsloth/Qwen3-Coder-30B-A3B-Instruct-GGUF",
        base: "Qwen/Qwen3-Coder-30B-A3B-Instruct",
        file: "Qwen3-Coder-30B-A3B-Instruct-Q3_K_M.gguf",
        size_mb: 14030,
        sha256: "30c83da425db2324444b6a6cecaf4c410038a2ec73a78de2436879dc0316a371",
        license: "Apache-2.0",
        params_b: 30.5,
        active_b: 3.3,
        moe: true,
        kv_kb: 52,
        good_for: &["coding"],
        tested: false,
        note: "Strong agentic coder. Mixture of experts; needs 24 GB+ of RAM when the GPU is small.",
    },
    Model {
        id: "qwen3.6-35b-a3b",
        name: "Qwen3.6 35B-A3B",
        repo: "unsloth/Qwen3.6-35B-A3B-GGUF",
        base: "Qwen/Qwen3.6-35B-A3B",
        file: "Qwen3.6-35B-A3B-UD-Q3_K_S.gguf",
        size_mb: 14648,
        sha256: "212ccdf37d416167ce8dcd7e3a59bcd45b30ac7531822a1e7bb79bfbacb2d1aa",
        license: "Apache-2.0",
        params_b: 35.0,
        active_b: 3.0,
        moe: true,
        kv_kb: 11,
        good_for: &["coding", "general", "security"],
        tested: false,
        note: "Top local coder in late 2026 (vendor reports SWE-bench Verified 73.4). Needs 24 GB+ of RAM.",
    },
];

pub fn find(id: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.id == id)
}

/// What the user wants the agent for (onboarding question).
pub const PURPOSES: &[(&str, &str)] = &[
    ("coding", "Writing and fixing code in my projects"),
    ("security", "Security research, CTFs, reverse engineering"),
    ("general", "General questions and everyday tasks"),
    ("writing", "Writing and documentation"),
];

#[derive(Debug, Clone, Serialize)]
pub struct Fit {
    pub model: Model,
    /// "gpu" (everything on the GPU), "split" (some layers or experts in RAM), "cpu"
    pub placement: String,
    /// Rough generation speed, tokens per second
    pub est_tokens_per_s: f32,
    pub context: u32,
    pub fits_disk: bool,
    pub why: String,
}

/// Compute buffers and runtime beside the weights and KV cache (MB). Measured on reference machine A with
/// llama.cpp b12977 Vulkan, 4B Q4_K_M, one slot, 8k q8_0 cache: 3,094 MiB in total = 2,382 weights + 624 cache
/// + ~90 compute. 150 keeps headroom for larger batches and other models.
pub const COMPUTE_MB: u64 = 150;
/// The smallest context an agent session is planned with (tokens, one slot).
pub const MIN_AGENT_CONTEXT: u64 = 8192;

/// Scores every catalog model on this hardware for this purpose; best first. Models that can't run are left out.
pub fn recommend(hw: &Hardware, purpose: &str) -> Vec<Fit> {
    let gpu_free = hw.best_gpu().map(|g| g.free_mb).unwrap_or(0);
    let ram_budget = hw.ram_mb.saturating_sub(6144); // leave Windows, the browser and other apps 6 GB
    let mut fits: Vec<Fit> = MODELS
        .iter()
        .filter_map(|m| {
            let need = m.size_mb + COMPUTE_MB + MIN_AGENT_CONTEXT * m.kv_kb as u64 / 1024;
            let (placement, gpu_share) = if gpu_free >= need {
                ("gpu", 1.0)
            } else if gpu_free > 1500 && need <= gpu_free + ram_budget {
                // MoE: attention and shared weights stay on the GPU, experts go to RAM, so only the active experts
                // are read from RAM per token. Dense: whole layers move to the CPU.
                ("split", ((gpu_free - 1000) as f32 / m.size_mb as f32).min(0.95))
            } else if need <= ram_budget {
                ("cpu", 0.0)
            } else {
                return None;
            };
            // Bytes read per token ≈ active share of the file. Effective bandwidths are conservative laptop figures
            // (calibrated on reference machine A: 4B Q4_K_M at ~50 tok/s fully on an RTX 3050 4 GB).
            let active_mb = m.size_mb as f32 * (m.active_b / m.params_b);
            let (gpu_bw, cpu_bw) = (125_000.0_f32, 25_000.0_f32); // MB/s
            let per_token_s = if m.moe && placement == "split" {
                active_mb * 0.35 / gpu_bw + active_mb * 0.65 / cpu_bw
            } else {
                active_mb * gpu_share / gpu_bw + active_mb * (1.0 - gpu_share) / cpu_bw
            };
            let est = (1.0 / per_token_s).min(120.0);
            let fits_disk = hw.disk_free_mb > m.size_mb + 1024;
            let purpose_match = m.good_for.iter().any(|g| *g == purpose);
            let why = format!(
                "{}{}{}",
                match placement {
                    "gpu" => "Runs fully on your GPU. ",
                    "split" => "Runs with part of it in system RAM. ",
                    _ => "Runs on your CPU only. ",
                },
                if purpose_match { "Suited to what you'll use it for. " } else { "" },
                if m.tested { "Tested end to end." } else { "Not yet tested by us." }
            );
            Some(Fit { model: m.clone(), placement: placement.into(), est_tokens_per_s: est, context: 12288, fits_disk, why })
        })
        .collect();
    // Usable speed first (an agent below ~8 tok/s feels broken), then fully-on-GPU (an agent re-reads long prompts
    // all the time, and prompt reading is many times slower with layers or experts in RAM: ~65 tok/s measured for a
    // 35B MoE on a 4 GB GPU), then purpose, disk, tested, and finally size.
    fits.sort_by(|a, b| {
        let score = |f: &Fit| {
            let usable = if f.est_tokens_per_s >= 8.0 { 1000.0 } else { 0.0 };
            let on_gpu = if f.placement == "gpu" { 300.0 } else { 0.0 };
            let purpose = if f.model.good_for.iter().any(|g| *g == purpose) { 100.0 } else { 0.0 };
            let disk = if f.fits_disk { 50.0 } else { 0.0 };
            let tested = if f.model.tested { 10.0 } else { 0.0 };
            usable + on_gpu + purpose + disk + tested + f.model.params_b.min(40.0)
        };
        score(b).partial_cmp(&score(a)).unwrap()
    });
    fits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hw::Gpu;

    fn laptop() -> Hardware {
        Hardware {
            os: "windows".into(),
            cpu: "Ryzen 7".into(),
            threads: 16,
            ram_mb: 15_600,
            ram_free_mb: 8000,
            disk_free_mb: 13_000,
            gpus: vec![Gpu { device: "Vulkan1".into(), name: "RTX 3050".into(), vram_mb: 3962, free_mb: 3600, integrated: false }],
        }
    }

    #[test]
    fn reference_laptop_gets_the_tested_4b_model_first() {
        let fits = recommend(&laptop(), "coding");
        assert_eq!(fits[0].model.id, "qwen3-4b-2507");
        assert_eq!(fits[0].placement, "gpu");
        // 30B-class MoE models need more RAM than this 16 GB laptop can spare
        assert!(fits.iter().all(|f| f.model.id != "qwen3-coder-30b-a3b"));
    }

    #[test]
    fn no_gpu_falls_back_to_cpu() {
        let mut hw = laptop();
        hw.gpus.clear();
        let fits = recommend(&hw, "general");
        assert!(fits.iter().all(|f| f.placement == "cpu"));
    }
}
