//! Minimal GGUF support for the Studio: read metadata and tensor infos, dequantize the weight types common in
//! downloadable models, and write rank-1 LoRA adapter files that llama.cpp loads.
//!
//! Dequantization follows ggml's reference code (ggml-quants.c) for F32, F16, BF16, Q8_0, Q4_0, Q4_1, Q5_0, Q5_1,
//! Q2_K, Q3_K, Q4_K, Q5_K and Q6_K. The i-quants (IQ*) are not supported: the Studio asks for a K-quant file.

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
            if n > 1 << 26 {
                bail!("corrupt GGUF array length {n}");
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
            let dims = (0..nd).map(|_| rd_u64(&mut r)).collect::<Result<Vec<_>>>()?;
            let kind = rd_u32(&mut r)?;
            let offset = rd_u64(&mut r)?;
            tensors.push(TensorInfo { name, dims, kind, offset });
        }
        let align = meta.get("general.alignment").and_then(Value::as_u64).unwrap_or(32);
        let pos = r.stream_position()?;
        let data_start = pos.div_ceil(align) * align;
        for t in &mut tensors {
            t.offset += data_start;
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
        let n = t.elements() as usize;
        let bytes = byte_size(t.kind, n).with_context(|| format!("{}: weight type {} is not supported (use a K-quant or Q8_0 file)", t.name, type_name(t.kind)))?;
        let mut f = File::open(&self.path)?;
        f.seek(SeekFrom::Start(t.offset))?;
        let mut raw = vec![0u8; bytes];
        f.read_exact(&mut raw)?;
        dequantize(t.kind, &raw, n)
    }
}

pub fn type_name(kind: u32) -> &'static str {
    match kind {
        0 => "F32", 1 => "F16", 2 => "Q4_0", 3 => "Q4_1", 6 => "Q5_0", 7 => "Q5_1", 8 => "Q8_0", 10 => "Q2_K",
        11 => "Q3_K", 12 => "Q4_K", 13 => "Q5_K", 14 => "Q6_K", 30 => "BF16", _ => "an i-quant or other type",
    }
}

/// (elements per block, bytes per block)
fn block(kind: u32) -> Option<(usize, usize)> {
    Some(match kind {
        0 => (1, 4), 1 => (1, 2), 30 => (1, 2),
        2 => (32, 18), 3 => (32, 20), 6 => (32, 22), 7 => (32, 24), 8 => (32, 34),
        10 => (256, 84), 11 => (256, 110), 12 => (256, 144), 13 => (256, 176), 14 => (256, 210),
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
            _ => bail!("unsupported weight type"),
        }
    }
    Ok(y)
}

/// One LoRA pair for a base tensor: `a` is [rank=1 × cols], `b` is [rows × rank=1] (both row-major f32).
pub struct LoraPair {
    pub base: String,
    pub a: Vec<f32>,
    pub b: Vec<f32>,
}

fn w_str(w: &mut impl Write, s: &str) -> std::io::Result<()> {
    w.write_all(&(s.len() as u64).to_le_bytes())?;
    w.write_all(s.as_bytes())
}

/// Writes a rank-1 LoRA adapter GGUF that llama.cpp accepts (`general.type = adapter`, `adapter.lora.alpha = 1`, so
/// the per-request scale is the strength).
pub fn write_lora(path: &Path, arch: &str, pairs: &[LoraPair]) -> Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    let mut tensors: Vec<(String, Vec<u64>, &[f32])> = Vec::new();
    for p in pairs {
        // ggml dims: lora_a [cols, 1], lora_b [1, rows]
        tensors.push((format!("{}.lora_a", p.base), vec![p.a.len() as u64, 1], &p.a));
        tensors.push((format!("{}.lora_b", p.base), vec![1, p.b.len() as u64], &p.b));
    }
    w.write_all(b"GGUF")?;
    w.write_all(&3u32.to_le_bytes())?;
    w.write_all(&(tensors.len() as u64).to_le_bytes())?;
    w.write_all(&4u64.to_le_bytes())?; // kv count
    for (k, v) in [("general.architecture", arch), ("general.type", "adapter"), ("adapter.type", "lora")] {
        w_str(&mut w, k)?;
        w.write_all(&8u32.to_le_bytes())?;
        w_str(&mut w, v)?;
    }
    w_str(&mut w, "adapter.lora.alpha")?;
    w.write_all(&6u32.to_le_bytes())?;
    w.write_all(&1.0f32.to_le_bytes())?;
    let mut offset = 0u64;
    for (name, dims, data) in &tensors {
        w_str(&mut w, name)?;
        w.write_all(&(dims.len() as u32).to_le_bytes())?;
        for d in dims {
            w.write_all(&d.to_le_bytes())?;
        }
        w.write_all(&0u32.to_le_bytes())?; // F32
        w.write_all(&offset.to_le_bytes())?;
        offset += ((data.len() * 4) as u64).div_ceil(32) * 32;
    }
    w.flush()?;
    let pos = w.get_ref().metadata()?.len();
    let pad = pos.div_ceil(32) * 32 - pos;
    w.write_all(&vec![0u8; pad as usize])?;
    for (_, _, data) in &tensors {
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        w.write_all(&bytes)?;
        let pad = (bytes.len() as u64).div_ceil(32) * 32 - bytes.len() as u64;
        w.write_all(&vec![0u8; pad as usize])?;
    }
    w.flush()?;
    Ok(())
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
    fn lora_roundtrip() {
        let dir = std::env::temp_dir().join(format!("gguf-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.gguf");
        let pairs = vec![LoraPair { base: "blk.0.ffn_down.weight".into(), a: vec![1.0, 2.0, 3.0], b: vec![-0.5, 0.5] }];
        write_lora(&p, "qwen3", &pairs).unwrap();
        let g = Gguf::open(&p).unwrap();
        assert_eq!(g.meta["general.type"].as_str(), Some("adapter"));
        assert_eq!(g.tensors.len(), 2);
        assert_eq!(g.tensors[0].dims, vec![3, 1]);
        assert_eq!(g.read_f32(&g.tensors[0]).unwrap(), vec![1.0, 2.0, 3.0]);
        assert_eq!(g.read_f32(&g.tensors[1]).unwrap(), vec![-0.5, 0.5]);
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
