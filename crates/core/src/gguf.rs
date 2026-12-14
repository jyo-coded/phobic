//! Minimal GGUF support for the Studio: read metadata and tensor infos, dequantize the weight types common in
//! downloadable models, and write LoRA adapter files that llama.cpp loads.
//!
//! Files come from strangers, so nothing in a header is believed: counts, sizes and positions are checked before they are
//! used, and a file that lies about them is refused here, before the engine sees it.
//!
//! Dequantization follows ggml's reference code (ggml-quants.c) for F32, F16, BF16, Q8_0, Q4_0, Q4_1, Q5_0, Q5_1,
//! Q2_K, Q3_K, Q4_K, Q5_K, Q6_K, IQ4_NL, IQ4_XS and MXFP4 (gpt-oss). The i-quants below 4 bits are not supported.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use anyhow::{bail, Context, Result};

#[derive(Debug, Clone)]
pub enum Value {
    U8(u8), I8(i8), U16(u16), I16(i16), U32(u32), I32(i32), F32(f32), Bool(bool), Str(String),
    Array(Vec<Value>), U64(u64), I64(i64), F64(f64),
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        if let Value::Str(s) = self { Some(s) } else { None }
    }
    pub fn as_u64(&self) -> Option<u64> {
        Some(match self {
            Value::U8(v) => *v as u64, Value::U16(v) => *v as u64, Value::U32(v) => *v as u64, Value::U64(v) => *v,
            Value::I8(v) => *v as u64, Value::I16(v) => *v as u64, Value::I32(v) => *v as u64, Value::I64(v) => *v as u64,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone)]
pub struct TensorInfo {
    pub name: String,
    /// ggml order: dims[0] is the row length (input size for a weight matrix)
    pub dims: Vec<u64>,
    pub kind: u32,
    /// Absolute offset of the data in the file
    pub offset: u64,
}

impl TensorInfo {
    pub fn elements(&self) -> u64 {
        self.dims.iter().product()
    }
}

pub struct Gguf {
    pub path: std::path::PathBuf,
    pub meta: HashMap<String, Value>,
    pub tensors: Vec<TensorInfo>,
}

fn rd<const N: usize>(r: &mut impl Read) -> Result<[u8; N]> {
    let mut b = [0u8; N];
    r.read_exact(&mut b)?;
    Ok(b)
}
fn rd_u32(r: &mut impl Read) -> Result<u32> { Ok(u32::from_le_bytes(rd(r)?)) }
fn rd_u64(r: &mut impl Read) -> Result<u64> { Ok(u64::from_le_bytes(rd(r)?)) }
fn rd_str(r: &mut impl Read) -> Result<String> {
    let n = rd_u64(r)?;
    if n > 1 << 24 {
        bail!("corrupt GGUF string length {n}");
    }
    let mut b = vec![0u8; n as usize];
    r.read_exact(&mut b)?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}
fn rd_value(r: &mut impl Read, t: u32) -> Result<Value> {
    Ok(match t {
        0 => Value::U8(rd::<1>(r)?[0]),
        1 => Value::I8(rd::<1>(r)?[0] as i8),
        2 => Value::U16(u16::from_le_bytes(rd(r)?)),
        3 => Value::I16(i16::from_le_bytes(rd(r)?)),
        4 => Value::U32(rd_u32(r)?),
        5 => Value::I32(i32::from_le_bytes(rd(r)?)),
        6 => Value::F32(f32::from_le_bytes(rd(r)?)),
        7 => Value::Bool(rd::<1>(r)?[0] != 0),
        8 => Value::Str(rd_str(r)?),
        9 => {
            let it = rd_u32(r)?;
            let n = rd_u64(r)?;
            if n > 1 << 26 || it == 9 {
                bail!("corrupt GGUF array ({n} entries of type {it})"); // arrays of arrays don't exist
            }
            let mut v = Vec::with_capacity(n.min(1 << 16) as usize);
            for _ in 0..n {
                v.push(rd_value(r, it)?);
            }
            Value::Array(v)
        }
        10 => Value::U64(rd_u64(r)?),
        11 => Value::I64(i64::from_le_bytes(rd(r)?)),
        12 => Value::F64(f64::from_le_bytes(rd(r)?)),
        other => bail!("unknown GGUF value type {other}"),
    })
}

impl Gguf {
    pub fn open(path: &Path) -> Result<Gguf> {
        let mut r = BufReader::new(File::open(path).with_context(|| format!("cannot open {}", path.display()))?);
        if &rd::<4>(&mut r)? != b"GGUF" {
            bail!("{} is not a GGUF file", path.display());
        }
        let version = rd_u32(&mut r)?;
        if version < 2 {
            bail!("GGUF version {version} is too old");
        }
        let n_tensors = rd_u64(&mut r)?;
        let n_kv = rd_u64(&mut r)?;
        if n_tensors > 1 << 20 || n_kv > 1 << 16 {
            bail!("corrupt GGUF header ({n_tensors} tensors, {n_kv} entries)");
        }
        let mut meta = HashMap::new();
        for _ in 0..n_kv {
            let k = rd_str(&mut r)?;
            let t = rd_u32(&mut r)?;
            meta.insert(k, rd_value(&mut r, t)?);
        }
        let mut tensors = Vec::with_capacity(n_tensors as usize);
        for _ in 0..n_tensors {
            let name = rd_str(&mut r)?;
            let nd = rd_u32(&mut r)?;
            if nd > 4 {
                bail!("corrupt GGUF: {name} has {nd} dimensions");
            }
            let dims = (0..nd).map(|_| rd_u64(&mut r)).collect::<Result<Vec<_>>>()?;
            if dims.iter().try_fold(1u64, |n, d| n.checked_mul(*d)).is_none_or(|n| n > 1 << 40) {
                bail!("corrupt GGUF: {name} can't have the size {dims:?}");
            }
            let kind = rd_u32(&mut r)?;
            let offset = rd_u64(&mut r)?;
            tensors.push(TensorInfo { name, dims, kind, offset });
        }
        let align = meta.get("general.alignment").and_then(Value::as_u64).unwrap_or(32);
        if !align.is_power_of_two() || align > 1 << 16 {
            bail!("corrupt GGUF alignment {align}");
        }
        let pos = r.stream_position()?;
        let data_start = pos.div_ceil(align) * align;
        let end = r.get_ref().metadata()?.len();
        for t in &mut tensors {
            t.offset = t.offset.checked_add(data_start).filter(|o| *o <= end).with_context(|| format!("{} is incomplete: {} lies beyond its end", path.display(), t.name))?;
        }
        Ok(Gguf { path: path.to_path_buf(), meta, tensors })
    }

    pub fn arch(&self) -> String {
        self.meta.get("general.architecture").and_then(Value::as_str).unwrap_or("llama").to_string()
    }

    pub fn get_u64(&self, key: &str) -> Option<u64> {
        self.meta.get(key).and_then(Value::as_u64)
    }

    /// Dequantized tensor as row-major f32, `rows = dims[1..].product()`, `cols = dims[0]`.
    pub fn read_f32(&self, t: &TensorInfo) -> Result<Vec<f32>> {
        self.read_slice(t, 0, t.elements() as usize)
    }

    /// One expert's matrix of a 3-D tensor (or the whole tensor when it has only two dimensions). Reading experts one
    /// by one keeps memory use small: all experts of one layer together can take gigabytes as f32.
    pub fn read_expert(&self, t: &TensorInfo, expert: usize) -> Result<Vec<f32>> {
        let n = (t.dims[0] * t.dims[1]) as usize;
        self.read_slice(t, expert * n, n)
    }

    /// Some rows of one expert's matrix (expert 0 for an ordinary one), for going through a big one in small steps.
    pub fn read_rows(&self, t: &TensorInfo, expert: usize, first: usize, rows: usize) -> Result<Vec<f32>> {
        let cols = t.dims[0] as usize;
        self.read_slice(t, (expert * t.dims[1] as usize + first) * cols, rows * cols)
    }

    fn read_slice(&self, t: &TensorInfo, start: usize, n: usize) -> Result<Vec<f32>> {
        let unsupported = || format!("{}: weight type {} is not supported (use a K-quant or Q8_0 file)", t.name, type_name(t.kind));
        let (skip, bytes) = (byte_size(t.kind, start).with_context(unsupported)?, byte_size(t.kind, n).with_context(unsupported)?);
        let mut f = File::open(&self.path)?;
        f.seek(SeekFrom::Start(t.offset + skip as u64))?;
        let mut raw = vec![0u8; bytes];
        f.read_exact(&mut raw)?;
        dequantize(t.kind, &raw, n)
    }
}

/// What the app needs to know about a model file to place it in memory and describe it. Read from the header only.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Info {
    pub arch: String,
    pub name: String,
    pub layers: u32,
    pub embedding: u32,
    /// Weights, billions
    pub params_b: f32,
    /// Weights used per token, billions (smaller for mixture-of-experts models)
    pub active_b: f32,
    pub size_mb: u64,
    /// Part of the file that holds expert weights (0 for dense models); these can stay in system RAM
    pub experts_mb: u64,
    pub experts: u32,
    pub experts_used: u32,
    /// Longest context the model was trained for
    pub context_max: u32,
    /// Conversation memory per token with 8-bit keys and values, KB. An upper bound: models with sliding-window or
    /// linear attention need less.
    pub kv_kb: u32,
    /// Most common weight format of the layers, e.g. "Q4_K". The word table is left out: files often keep it more precise,
    /// and in a small model it outweighs everything else.
    pub format: String,
    pub has_chat_template: bool,
    /// The Studio can read every weight it needs
    pub studio_ok: bool,
}

/// Tensors that write into the residual stream, the ones a refusal adapter changes. `ssm_out` is the output of the linear
/// attention that Qwen3.5 and later have in most of their layers.
pub const WRITERS: [&str; 5] = ["attn_output.weight", "ffn_down.weight", "ffn_down_exps.weight", "ffn_down_shexp.weight", "ssm_out.weight"];

impl Gguf {
    pub fn info(&self) -> Info {
        let arch = self.arch();
        let n = |k: &str| self.get_u64(&format!("{arch}.{k}")).unwrap_or(0);
        let per_layer = |k: &str| match self.meta.get(&format!("{arch}.{k}")) {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_u64).max().unwrap_or(0), // differs per layer: take the largest
            Some(v) => v.as_u64().unwrap_or(0),
            None => 0,
        };
        let (layers, embedding, heads) = (n("block_count"), n("embedding_length"), per_layer("attention.head_count"));
        let heads_kv = per_layer("attention.head_count_kv").max(if self.meta.contains_key(&format!("{arch}.attention.head_count_kv")) { 0 } else { heads });
        let head_dim = |k: &str| Some(n(k)).filter(|v| *v > 0).unwrap_or(if heads > 0 { embedding / heads } else { 0 });
        let bytes = |t: &TensorInfo| byte_size(t.kind, t.elements() as usize).unwrap_or(t.elements() as usize / 2) as u64;
        let is_expert = |t: &TensorInfo| t.name.contains("_exps.");
        let total: u64 = self.tensors.iter().map(TensorInfo::elements).sum();
        let expert_weights: u64 = self.tensors.iter().filter(|t| is_expert(t)).map(TensorInfo::elements).sum();
        let (experts, used) = (n("expert_count"), n("expert_used_count"));
        let active = total - expert_weights + if experts > 0 { expert_weights * used / experts } else { 0 };
        let mut kinds: HashMap<u32, u64> = HashMap::new();
        for t in self.tensors.iter().filter(|t| t.dims.len() > 1 && t.name.starts_with("blk.")) {
            *kinds.entry(t.kind).or_default() += t.elements();
        }
        // 8-bit keys and values: 34 bytes per 32 numbers
        let kv_bytes = layers * heads_kv * (head_dim("attention.key_length") + head_dim("attention.value_length")) * 34 / 32;
        Info {
            name: self.meta.get("general.name").and_then(Value::as_str).unwrap_or_default().to_string(),
            layers: layers as u32,
            embedding: embedding as u32,
            params_b: total as f32 / 1e9,
            active_b: active as f32 / 1e9,
            size_mb: self.tensors.iter().map(bytes).sum::<u64>() / 1_048_576,
            experts_mb: self.tensors.iter().filter(|t| is_expert(t)).map(bytes).sum::<u64>() / 1_048_576,
            experts: experts as u32,
            experts_used: used as u32,
            context_max: n("context_length") as u32,
            kv_kb: kv_bytes.div_ceil(1024) as u32,
            format: kinds.into_iter().max_by_key(|(_, n)| *n).map(|(k, _)| type_name(k)).unwrap_or("").to_string(),
            has_chat_template: self.meta.contains_key("tokenizer.chat_template"),
            studio_ok: {
                let mut writers = self.tensors.iter().filter(|t| WRITERS.iter().any(|w| t.name.ends_with(w))).peekable();
                writers.peek().is_some() && writers.all(|t| block(t.kind).is_some())
            },
            arch,
        }
    }
}

pub fn type_name(kind: u32) -> &'static str {
    match kind {
        0 => "F32", 1 => "F16", 2 => "Q4_0", 3 => "Q4_1", 6 => "Q5_0", 7 => "Q5_1", 8 => "Q8_0", 10 => "Q2_K",
        11 => "Q3_K", 12 => "Q4_K", 13 => "Q5_K", 14 => "Q6_K", 20 => "IQ4_NL", 23 => "IQ4_XS", 30 => "BF16",
        39 => "MXFP4", _ => "an i-quant below 4 bits or another type",
    }
}

/// (elements per block, bytes per block)
fn block(kind: u32) -> Option<(usize, usize)> {
    Some(match kind {
        0 => (1, 4), 1 => (1, 2), 30 => (1, 2),
        2 => (32, 18), 3 => (32, 20), 6 => (32, 22), 7 => (32, 24), 8 => (32, 34),
        10 => (256, 84), 11 => (256, 110), 12 => (256, 144), 13 => (256, 176), 14 => (256, 210),
        20 => (32, 18), 23 => (256, 136), 39 => (32, 17),
        _ => return None,
    })
}

pub fn byte_size(kind: u32, n: usize) -> Option<usize> {
    let (be, bb) = block(kind)?;
    Some(n / be * bb)
}

fn f16(b: &[u8]) -> f32 {
    let h = u16::from_le_bytes([b[0], b[1]]);
    let sign = ((h >> 15) as u32) << 31;
    let exp = ((h >> 10) & 0x1f) as u32;
    let man = (h & 0x3ff) as u32;
    let bits = if exp == 0 {
        if man == 0 {
            sign
        } else {
            // subnormal: normalize
            let mut e = 127 - 15 + 1;
            let mut m = man;
            while m & 0x400 == 0 {
                m <<= 1;
                e -= 1;
            }
            sign | ((e as u32) << 23) | ((m & 0x3ff) << 13)
        }
    } else if exp == 31 {
        sign | 0x7f80_0000 | (man << 13)
    } else {
        sign | ((exp + 127 - 15) << 23) | (man << 13)
    };
    f32::from_bits(bits)
}

fn scale_min_k4(j: usize, q: &[u8]) -> (u8, u8) {
    if j < 4 {
        (q[j] & 63, q[j + 4] & 63)
    } else {
        ((q[j + 4] & 0xF) | ((q[j - 4] >> 6) << 4), (q[j + 4] >> 4) | ((q[j] >> 6) << 4))
    }
}

/// The 16 values a 4-bit code stands for in the IQ4 formats, and in MXFP4 (a 4-bit float).
const IQ4: [i8; 16] = [-127, -104, -83, -65, -49, -35, -22, -10, 1, 13, 25, 38, 53, 69, 89, 113];
const MXFP4: [i8; 16] = [0, 1, 2, 3, 4, 6, 8, 12, 0, -1, -2, -3, -4, -6, -8, -12];

pub fn dequantize(kind: u32, raw: &[u8], n: usize) -> Result<Vec<f32>> {
    let (be, bb) = block(kind).context("unsupported weight type")?;
    if n % be != 0 || raw.len() < n / be * bb {
        bail!("tensor data size does not match its shape");
    }
    let mut y = Vec::with_capacity(n);
    for blk in raw.chunks_exact(bb).take(n / be) {
        match kind {
            0 => y.push(f32::from_le_bytes([blk[0], blk[1], blk[2], blk[3]])),
            1 => y.push(f16(blk)),
            30 => y.push(f32::from_bits((u16::from_le_bytes([blk[0], blk[1]]) as u32) << 16)),
            8 => {
                let d = f16(&blk[0..2]);
                y.extend(blk[2..34].iter().map(|&q| d * (q as i8) as f32));
            }
            2 => {
                let d = f16(&blk[0..2]);
                let qs = &blk[2..18];
                y.extend(qs.iter().map(|&q| ((q & 0xF) as i32 - 8) as f32 * d));
                y.extend(qs.iter().map(|&q| ((q >> 4) as i32 - 8) as f32 * d));
            }
            3 => {
                let (d, m) = (f16(&blk[0..2]), f16(&blk[2..4]));
                let qs = &blk[4..20];
                y.extend(qs.iter().map(|&q| (q & 0xF) as f32 * d + m));
                y.extend(qs.iter().map(|&q| (q >> 4) as f32 * d + m));
            }
            6 | 7 => {
                let (d, m, rest) = if kind == 6 { (f16(&blk[0..2]), 0.0, &blk[2..]) } else { (f16(&blk[0..2]), f16(&blk[2..4]), &blk[4..]) };
                let qh = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]);
                let qs = &rest[4..20];
                let off = if kind == 6 { 16 } else { 0 };
                let lo: Vec<f32> = (0..16).map(|j| {
                    let v = (qs[j] & 0xF) as u32 | (((qh >> j) << 4) & 0x10);
                    (v as i32 - off) as f32 * d + m
                }).collect();
                let hi: Vec<f32> = (0..16).map(|j| {
                    let v = (qs[j] >> 4) as u32 | ((qh >> (j + 12)) & 0x10);
                    (v as i32 - off) as f32 * d + m
                }).collect();
                y.extend(lo);
                y.extend(hi);
            }
            10 => {
                let (scales, qs) = (&blk[0..16], &blk[16..80]);
                let (d, dmin) = (f16(&blk[80..82]), f16(&blk[82..84]));
                let mut is = 0;
                for n0 in [0usize, 32] {
                    let q = &qs[n0..n0 + 32];
                    for shift in [0u32, 2, 4, 6] {
                        for half in 0..2 {
                            let sc = scales[is];
                            is += 1;
                            let (dl, ml) = (d * (sc & 0xF) as f32, dmin * (sc >> 4) as f32);
                            for l in 0..16 {
                                y.push(dl * ((q[half * 16 + l] >> shift) & 3) as f32 - ml);
                            }
                        }
                    }
                }
            }
            11 => {
                let (hm, qs, sraw) = (&blk[0..32], &blk[32..96], &blk[96..108]);
                let d_all = f16(&blk[108..110]);
                let mut aux = [0u32; 4];
                for (i, a) in aux.iter_mut().enumerate().take(3) {
                    *a = u32::from_le_bytes([sraw[i * 4], sraw[i * 4 + 1], sraw[i * 4 + 2], sraw[i * 4 + 3]]);
                }
                let (k1, k2) = (0x0303_0303u32, 0x0f0f_0f0fu32);
                let tmp = aux[2];
                aux[2] = ((aux[0] >> 4) & k2) | (((tmp >> 4) & k1) << 4);
                aux[3] = ((aux[1] >> 4) & k2) | (((tmp >> 6) & k1) << 4);
                aux[0] = (aux[0] & k2) | ((tmp & k1) << 4);
                aux[1] = (aux[1] & k2) | (((tmp >> 2) & k1) << 4);
                let scales: Vec<i8> = aux.iter().flat_map(|a| a.to_le_bytes()).map(|b| b as i8).collect();
                let (mut is, mut m) = (0usize, 1u8);
                for n0 in [0usize, 32] {
                    let q = &qs[n0..n0 + 32];
                    for shift in [0u32, 2, 4, 6] {
                        for half in 0..2 {
                            let dl = d_all * (scales[is] as i32 - 32) as f32;
                            is += 1;
                            for l in 0..16 {
                                let idx = half * 16 + l;
                                let v = ((q[idx] >> shift) & 3) as i32 - if hm[idx] & m != 0 { 0 } else { 4 };
                                y.push(dl * v as f32);
                            }
                        }
                        m <<= 1;
                    }
                }
            }
            12 | 13 => {
                let (d, dmin, sc) = (f16(&blk[0..2]), f16(&blk[2..4]), &blk[4..16]);
                let (qh, ql) = if kind == 13 { (&blk[16..48], &blk[48..176]) } else { (&blk[0..0], &blk[16..144]) };
                let (mut u1, mut u2) = (1u8, 2u8);
                for (jj, j) in (0..256).step_by(64).enumerate() {
                    let q = &ql[jj * 32..jj * 32 + 32];
                    let _ = j;
                    let (s1, m1) = scale_min_k4(jj * 2, sc);
                    let (s2, m2) = scale_min_k4(jj * 2 + 1, sc);
                    let (d1, mm1, d2, mm2) = (d * s1 as f32, dmin * m1 as f32, d * s2 as f32, dmin * m2 as f32);
                    for l in 0..32 {
                        let hb = if kind == 13 && qh[l] & u1 != 0 { 16 } else { 0 };
                        y.push(d1 * ((q[l] & 0xF) + hb) as f32 - mm1);
                    }
                    for l in 0..32 {
                        let hb = if kind == 13 && qh[l] & u2 != 0 { 16 } else { 0 };
                        y.push(d2 * ((q[l] >> 4) + hb) as f32 - mm2);
                    }
                    u1 <<= 2;
                    u2 <<= 2;
                }
            }
            14 => {
                let (ql, qh, sc) = (&blk[0..128], &blk[128..192], &blk[192..208]);
                let d = f16(&blk[208..210]);
                let mut out = [0f32; 256];
                for (h, base) in [0usize, 128].into_iter().enumerate() {
                    let (ql, qh, sc) = (&ql[h * 64..], &qh[h * 32..], &sc[h * 8..]);
                    for l in 0..32 {
                        let is = l / 16;
                        let q1 = ((ql[l] & 0xF) | ((qh[l] & 3) << 4)) as i32 - 32;
                        let q2 = ((ql[l + 32] & 0xF) | (((qh[l] >> 2) & 3) << 4)) as i32 - 32;
                        let q3 = ((ql[l] >> 4) | (((qh[l] >> 4) & 3) << 4)) as i32 - 32;
                        let q4 = ((ql[l + 32] >> 4) | (((qh[l] >> 6) & 3) << 4)) as i32 - 32;
                        out[base + l] = d * (sc[is] as i8) as f32 * q1 as f32;
                        out[base + l + 32] = d * (sc[is + 2] as i8) as f32 * q2 as f32;
                        out[base + l + 64] = d * (sc[is + 4] as i8) as f32 * q3 as f32;
                        out[base + l + 96] = d * (sc[is + 6] as i8) as f32 * q4 as f32;
                    }
                }
                y.extend_from_slice(&out);
            }
            20 | 39 => {
                let (d, table, qs) = if kind == 20 {
                    (f16(&blk[0..2]), &IQ4, &blk[2..18])
                } else {
                    // a shared exponent: the block's scale is half of 2^(e-127)
                    let e = blk[0];
                    (f32::from_bits(if e < 2 { 0x0020_0000 << e } else { (e as u32 - 1) << 23 }), &MXFP4, &blk[1..17])
                };
                y.extend(qs.iter().map(|&q| d * table[(q & 0xF) as usize] as f32));
                y.extend(qs.iter().map(|&q| d * table[(q >> 4) as usize] as f32));
            }
            23 => {
                let d = f16(&blk[0..2]);
                let high = u16::from_le_bytes([blk[2], blk[3]]);
                let (low, mut qs) = (&blk[4..8], &blk[8..136]);
                for ib in 0..8 {
                    let ls = ((low[ib / 2] >> (4 * (ib % 2))) & 0xF) as i32 | ((((high >> (2 * ib)) & 3) as i32) << 4);
                    let dl = d * (ls - 32) as f32;
                    y.extend(qs[..16].iter().map(|&q| dl * IQ4[(q & 0xF) as usize] as f32));
                    y.extend(qs[..16].iter().map(|&q| dl * IQ4[(q >> 4) as usize] as f32));
                    qs = &qs[16..];
                }
            }
            _ => bail!("unsupported weight type"),
        }
    }
    Ok(y)
}

/// One LoRA pair for a base tensor: `a` is [rank=1 × cols], `b` is [rows × rank=1] (both row-major f32). For the
/// expert tensors of a mixture-of-experts model both hold one such vector per expert, one after the other.
pub struct LoraPair {
    pub base: String,
    pub a: Vec<f32>,
    pub b: Vec<f32>,
    /// 0 for an ordinary weight matrix
    pub experts: usize,
}

impl LoraPair {
    pub fn bytes(&self) -> u64 {
        (self.a.len() + self.b.len()) as u64 * 4
    }
}

fn w_str(w: &mut impl Write, s: &str) -> std::io::Result<()> {
    w.write_all(&(s.len() as u64).to_le_bytes())?;
    w.write_all(s.as_bytes())
}

/// One tensor of an adapter file.
pub struct Block<'a> {
    pub name: String,
    pub dims: Vec<u64>,
    pub data: &'a [f32],
    /// Two bytes for a number instead of four
    pub half: bool,
}

/// Writes a LoRA adapter GGUF that llama.cpp accepts. A layer's change is multiplied by `alpha` / its rank (0: by 1) and
/// by the strength of the request.
pub fn write_adapter(path: &Path, arch: &str, alpha: f32, blocks: &[Block]) -> Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    w.write_all(b"GGUF")?;
    w.write_all(&3u32.to_le_bytes())?;
    w.write_all(&(blocks.len() as u64).to_le_bytes())?;
    w.write_all(&4u64.to_le_bytes())?; // kv count
    for (k, v) in [("general.architecture", arch), ("general.type", "adapter"), ("adapter.type", "lora")] {
        w_str(&mut w, k)?;
        w.write_all(&8u32.to_le_bytes())?;
        w_str(&mut w, v)?;
    }
    w_str(&mut w, "adapter.lora.alpha")?;
    w.write_all(&6u32.to_le_bytes())?;
    w.write_all(&alpha.to_le_bytes())?;
    let mut offset = 0u64;
    for b in blocks {
        w_str(&mut w, &b.name)?;
        w.write_all(&(b.dims.len() as u32).to_le_bytes())?;
        for d in &b.dims {
            w.write_all(&d.to_le_bytes())?;
        }
        w.write_all(&(b.half as u32).to_le_bytes())?; // 0: F32, 1: F16
        w.write_all(&offset.to_le_bytes())?;
        offset += (b.data.len() as u64 * if b.half { 2 } else { 4 }).div_ceil(32) * 32;
    }
    w.flush()?;
    let pad = |n: u64| vec![0u8; (n.div_ceil(32) * 32 - n) as usize];
    let pos = w.get_ref().metadata()?.len();
    w.write_all(&pad(pos))?;
    for b in blocks {
        let bytes: Vec<u8> = if b.half { b.data.iter().flat_map(|v| to_f16(*v).to_le_bytes()).collect() } else { b.data.iter().flat_map(|v| v.to_le_bytes()).collect() };
        w.write_all(&bytes)?;
        w.write_all(&pad(bytes.len() as u64))?;
    }
    w.flush()?;
    Ok(())
}

/// Writes a rank-1 adapter (alpha 1, so the strength of a request is the strength).
pub fn write_lora(path: &Path, arch: &str, pairs: &[LoraPair]) -> Result<()> {
    let mut blocks = Vec::new();
    for p in pairs {
        // ggml dims: lora_a [cols, 1], lora_b [1, rows]; for experts a third dimension counts them
        let n = p.experts.max(1) as u64;
        let dims = |x: u64, y: u64| if p.experts > 0 { vec![x, y, n] } else { vec![x, y] };
        blocks.push(Block { name: format!("{}.lora_a", p.base), dims: dims(p.a.len() as u64 / n, 1), data: &p.a, half: false });
        blocks.push(Block { name: format!("{}.lora_b", p.base), dims: dims(1, p.b.len() as u64 / n), data: &p.b, half: false });
    }
    write_adapter(path, arch, 1.0, &blocks)
}

/// The nearest number with 16 bits.
fn to_f16(x: f32) -> u16 {
    let b = x.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let size = x.abs();
    if size.is_nan() {
        return sign | 0x7e00;
    }
    if size >= 65520.0 {
        return sign | 0x7c00; // too big: infinite
    }
    if size < 6.103_515_6e-5 {
        return sign | (size * 16_777_216.0).round_ties_even() as u16; // counted in steps of 2^-24
    }
    let (exp, frac) = (((b >> 23) & 0xff) as u32 - 112, b & 0x7f_ffff);
    let (kept, rest) = ((exp << 10) | (frac >> 13), frac & 0x1fff);
    // rounding up may carry into the exponent, which is right
    sign | (kept + (rest > 0x1000 || (rest == 0x1000 && kept & 1 == 1)) as u32) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f16_conversion() {
        assert_eq!(f16(&0x3c00u16.to_le_bytes()), 1.0);
        assert_eq!(f16(&0xc000u16.to_le_bytes()), -2.0);
        assert_eq!(f16(&0x0000u16.to_le_bytes()), 0.0);
        assert!((f16(&0x0001u16.to_le_bytes()) - 5.960_464_5e-8).abs() < 1e-12); // smallest subnormal
        // there and back: every 16-bit number is its own nearest one
        for bits in (0..=u16::MAX).filter(|b| (b >> 10) & 0x1f != 0x1f) {
            assert_eq!(to_f16(f16(&bits.to_le_bytes())), bits, "{bits:#06x}");
        }
        assert_eq!((to_f16(1.0 + 1.0 / 2048.0), to_f16(1.0 + 3.0 / 2048.0), to_f16(2047.9999)), (0x3c00, 0x3c02, 0x6800), "ties go to the even one, and a carry into the exponent is right");
        assert_eq!((to_f16(1e9), to_f16(-1e9), to_f16(1e-12)), (0x7c00, 0xfc00, 0));
    }

    #[test]
    fn q8_0_block() {
        let mut blk = 0x3800u16.to_le_bytes().to_vec(); // d = 0.5
        blk.extend((0..32).map(|i| (i as i8 - 16) as u8));
        let y = dequantize(8, &blk, 32).unwrap();
        assert_eq!(y[0], -8.0);
        assert_eq!(y[31], 7.5);
    }

    #[test]
    fn four_bit_float_and_lookup_blocks() {
        // MXFP4: exponent 128 → scale 1; codes 1 (=1) and 15 (=-12)
        let mut blk = vec![128u8];
        blk.extend([0xF1u8; 16]);
        let y = dequantize(39, &blk, 32).unwrap();
        assert_eq!((y[0], y[16]), (1.0, -12.0));
        // IQ4_XS: d = 1, every group scale 33 → factor 1; codes 0 (=-127) and 15 (=113)
        let mut blk = 0x3c00u16.to_le_bytes().to_vec();
        blk.extend(0xAAAAu16.to_le_bytes()); // high bits: 2 for every group → 32
        blk.extend([0x11u8; 4]); // low bits: 1
        blk.extend([0xF0u8; 128]);
        let y = dequantize(23, &blk, 256).unwrap();
        assert_eq!((y[0], y[16], y[255]), (-127.0, 113.0, 113.0));
    }

    /// Qwen3.5 0.8B Q4_K_M: the word table alone is a third of the model, and more precise than the rest.
    #[test]
    fn the_word_table_does_not_name_the_format() {
        let t = |name: &str, rows, kind| TensorInfo { name: name.into(), dims: vec![1024, rows], kind, offset: 0 };
        let tensors = vec![t("token_embd.weight", 248_320, 14), t("blk.0.ffn_up.weight", 3584, 12), t("blk.0.ffn_gate.weight", 3584, 12), t("blk.0.ffn_down.weight", 3584, 14)];
        assert_eq!(Gguf { path: Default::default(), meta: HashMap::new(), tensors }.info().format, "Q4_K");
    }

    #[test]
    fn lora_roundtrip() {
        let dir = std::env::temp_dir().join(format!("gguf-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.gguf");
        let pairs = vec![
            LoraPair { base: "blk.0.ffn_down.weight".into(), a: vec![1.0, 2.0, 3.0], b: vec![-0.5, 0.5], experts: 0 },
            LoraPair { base: "blk.0.ffn_down_exps.weight".into(), a: vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0], b: vec![-0.5, 0.5, -0.5, 0.5], experts: 2 },
        ];
        write_lora(&p, "qwen3", &pairs).unwrap();
        let g = Gguf::open(&p).unwrap();
        assert_eq!(g.meta["general.type"].as_str(), Some("adapter"));
        assert_eq!(g.tensors.len(), 4);
        assert_eq!(g.tensors[0].dims, vec![3, 1]);
        assert_eq!((g.tensors[2].dims.clone(), g.tensors[3].dims.clone()), (vec![3, 1, 2], vec![1, 2, 2]));
        assert_eq!(g.read_expert(&g.tensors[2], 1).unwrap(), vec![4.0, 5.0, 6.0]);
        assert_eq!(g.read_f32(&g.tensors[0]).unwrap(), vec![1.0, 2.0, 3.0]);
        assert_eq!(g.read_f32(&g.tensors[1]).unwrap(), vec![-0.5, 0.5]);
        assert_eq!((g.read_rows(&g.tensors[2], 1, 0, 1).unwrap(), g.read_rows(&g.tensors[3], 1, 1, 1).unwrap()), (vec![4.0, 5.0, 6.0], vec![0.5]));

        // two bytes for a number are enough, and the strength is kept
        let (x, y) = ([0.1f32, -2.5, 3e-6, 0.0], [1.0f32, 65504.0]);
        write_adapter(&dir.join("b.gguf"), "qwen3", 4.0, &[Block { name: "t.lora_a".into(), dims: vec![2, 2], data: &x, half: true }, Block { name: "t.lora_b".into(), dims: vec![2, 1], data: &y, half: false }]).unwrap();
        let c = Gguf::open(&dir.join("b.gguf")).unwrap();
        assert!(matches!(c.meta["adapter.lora.alpha"], Value::F32(a) if a == 4.0) && c.arch() == "qwen3");
        assert!(c.read_f32(&c.tensors[0]).unwrap().iter().zip(&x).all(|(a, b)| (a - b).abs() <= b.abs() * 6e-4 + 3e-8) && c.read_f32(&c.tensors[1]).unwrap() == y);
        std::fs::remove_dir_all(dir).ok();
    }

    /// Headers that lie must end in an error, not in a crash or a huge allocation.
    #[test]
    fn hostile_files_are_refused() {
        let dir = std::env::temp_dir().join(format!("gguf-hostile-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.gguf");
        let head = |tensors: u64, kv: u64, rest: &[u8]| [b"GGUF".as_slice(), &3u32.to_le_bytes(), &tensors.to_le_bytes(), &kv.to_le_bytes(), rest].concat();
        let s = |t: &str| [(t.len() as u64).to_le_bytes().as_slice(), t.as_bytes()].concat();
        let tensor = |dims: &[u64], kind: u32, offset: u64| [s("t"), (dims.len() as u32).to_le_bytes().to_vec(), dims.iter().flat_map(|d| d.to_le_bytes()).collect(), kind.to_le_bytes().to_vec(), offset.to_le_bytes().to_vec()].concat();
        let nested = [s("k"), 9u32.to_le_bytes().to_vec(), [9u32.to_le_bytes().as_slice(), &1u64.to_le_bytes()].concat().repeat(50_000)].concat();
        for (what, bytes) in [
            ("no file of this kind", b"PK\x03\x04 something else".to_vec()),
            ("cut off", b"GGUF\x03\0\0".to_vec()),
            ("more tensors than exist", head(u64::MAX, 0, &[])),
            ("arrays in arrays in arrays", head(0, 1, &nested)),
            ("an endless name", head(0, 1, &u64::MAX.to_le_bytes())),
            ("an alignment of nothing", head(0, 1, &[s("general.alignment"), 4u32.to_le_bytes().to_vec(), 0u32.to_le_bytes().to_vec()].concat())),
            ("too many dimensions", head(1, 0, &tensor(&[1; 9], 0, 0))),
            ("a size that overflows", head(1, 0, &tensor(&[u64::MAX, 8], 0, 0))),
            ("data beyond the end", head(1, 0, &tensor(&[4, 4], 0, 1 << 40))),
            ("a position that overflows", head(1, 0, &tensor(&[4, 4], 0, u64::MAX))),
        ] {
            std::fs::write(&p, bytes).unwrap();
            assert!(Gguf::open(&p).is_err(), "{what}");
        }
        // the header is fine, and only a part of the data is there
        let mut cut = head(1, 0, &tensor(&[64, 64], 0, 0));
        cut.resize(cut.len().div_ceil(32) * 32 + 100, 0);
        std::fs::write(&p, cut).unwrap();
        let g = Gguf::open(&p).unwrap();
        assert!(g.read_f32(&g.tensors[0]).is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    /// Compares dequantization with gguf-py's on a real model, when the dev model and reference dump exist
    /// (made by spikes/toggle/dump_reference.py). Run with `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn matches_reference_on_dev_model() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.dev");
        let g = Gguf::open(&root.join("models/Qwen3-4B-Instruct-2507-Q4_K_M.gguf")).unwrap();
        let refs: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(root.join("out/dequant_reference.json")).unwrap()).unwrap();
        for (name, expected) in refs.as_object().unwrap() {
            let t = g.tensors.iter().find(|t| &t.name == name).unwrap();
            let got = g.read_f32(t).unwrap();
            let exp: Vec<f64> = expected.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            for (i, e) in exp.iter().enumerate() {
                assert!((got[i] as f64 - e).abs() <= 1e-5 * e.abs().max(1e-3), "{name}[{i}]: {} vs {e} ({})", got[i], type_name(t.kind));
            }
        }
    }
}
