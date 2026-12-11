"""Writes gguf-py's dequantization of a few dev-model tensors (one per weight type) as a reference for the Rust
reader's test (crates/core/src/gguf.rs, matches_reference_on_dev_model)."""
import json
import gguf
from common import DEV, MODEL

reader = gguf.GGUFReader(str(MODEL))
picked, out = set(), {}
for t in reader.tensors:
    kind = t.tensor_type.name
    if kind in picked or len(t.shape) != 2:
        continue
    picked.add(kind)
    vals = gguf.quants.dequantize(t.data, t.tensor_type).reshape(-1)[:2048]
    out[t.name] = [float(v) for v in vals]
    print(t.name, kind)
(DEV / "out" / "dequant_reference.json").write_text(json.dumps(out))
