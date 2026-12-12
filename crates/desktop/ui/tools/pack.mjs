// Builds the optional packages into pack/: one file each to install, and index.json, which is built into the app and
// names the only files it will ever load. The same sources give the same bytes. Run: npm run pack
import { createHash } from "node:crypto";
import { mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { crc32, deflateRawSync } from "node:zlib";
import { build } from "vite";

const ui = dirname(dirname(fileURLToPath(import.meta.url))), packages = join(ui, "../../../packages"), out = join(ui, "pack");

/** An ordinary zip file without dates, so that it doesn't change when nothing changed. */
function zip(files) {
  const body = [], list = [];
  let at = 0;
  for (const [name, data] of files) {
    const n = Buffer.from(name), packed = deflateRawSync(data, { level: 9 }), head = Buffer.alloc(30), entry = Buffer.alloc(46);
    for (const [b, i] of [[head, 4], [entry, 6]]) {
      [20, 0x800, 8, 0, 0x21].forEach((v, k) => b.writeUInt16LE(v, i + k * 2));
      [crc32(data), packed.length, data.length].forEach((v, k) => b.writeUInt32LE(v, i + 10 + k * 4));
      b.writeUInt16LE(n.length, i + 22);
    }
    head.writeUInt32LE(0x04034b50, 0);
    entry.writeUInt32LE(0x02014b50, 0);
    entry.writeUInt16LE(20, 4);
    entry.writeUInt32LE(at, 42);
    body.push(head, n, packed);
    list.push(entry, n);
    at += 30 + n.length + packed.length;
  }
  const size = list.reduce((s, b) => s + b.length, 0), end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  [files.length, files.length].forEach((v, k) => end.writeUInt16LE(v, 8 + k * 2));
  [size, at].forEach((v, k) => end.writeUInt32LE(v, 12 + k * 4));
  return Buffer.concat([...body, ...list, end]);
}

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
const index = [];
for (const id of readdirSync(packages)) {
  const at = join(packages, id), manifest = JSON.parse(readFileSync(join(at, "manifest.json"), "utf8"));
  const { output } = await build({ root: at, configFile: false, logLevel: "warn", build: { write: false, target: "chrome120", modulePreload: false, rollupOptions: { input: join(at, "src/index.ts"), preserveEntrySignatures: "strict" } } });
  const files = [["js/index.js", Buffer.from(output[0].code)], ...["manifest.json", "NOTICE.md"].map((f) => [f, readFileSync(join(at, f))]), ...readdirSync(join(at, "fonts")).map((f) => [`fonts/${f}`, readFileSync(join(at, "fonts", f))])];
  const data = zip(files), file = `${id}-${manifest.version}.zip`;
  writeFileSync(join(out, file), data);
  // url: where it can be downloaded once it is published. Empty: it comes beside the app
  index.push({ ...manifest, file, size: data.length, sha256: createHash("sha256").update(data).digest("hex"), url: manifest.url ?? "" });
  console.log(`${file}: ${(data.length / 1024).toFixed(0)} KB, code ${(output[0].code.length / 1024).toFixed(1)} KB (${(deflateRawSync(output[0].code).length / 1024).toFixed(1)} KB packed)`);
}
writeFileSync(join(out, "index.json"), JSON.stringify(index, null, 1));
