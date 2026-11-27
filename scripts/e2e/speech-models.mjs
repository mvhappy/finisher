// The verified model store the "speech" e2e scenario and the ONNX model rows read
// (`FIN_MODELS_DIR`, 8C Task 22): `<store>/<sha256>/<file>` for every row of
// `resources/plugins/bundled/speech/models.lock.json`, the layout `scripts/models/convert/convert.py
// --store` writes and `crates/fin-analyze/tests/support` reads. Each file is fetched from its
// commit-pinned URL only when it is missing, checked against its pinned size and SHA-256 before it
// is renamed into place, and made read-only; a present file is re-hashed with `--verify`.
//
//   node scripts/e2e/speech-models.mjs --store <dir> [--verify]
//
// The store lives outside the checkout (about 6.4 GB, 6.0 GiB); CI caches it by the lock's hash
// (`.github/workflows/speech-models.yml`).
import { chmodSync, existsSync, mkdirSync, readFileSync } from "node:fs";
import { isAbsolute, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { fetchPinned, verifyFile } from "../archive.mjs";

export const LOCK = fileURLToPath(new URL("../../resources/plugins/bundled/speech/models.lock.json", import.meta.url));

const HEX64 = /^[0-9a-f]{64}$/;
const PLAIN = /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;

/** Every file the lock pins, as `{model, dir, name, url, sha256, bytes}` (dir relative to the store). */
export function lockFiles(lock) {
  const out = [];
  for (const m of lock.models ?? []) {
    if (!HEX64.test(m.sha256 ?? "")) throw new Error(`model ${m.id}: no pinned SHA-256`);
    for (const f of m.files ?? []) {
      if (!PLAIN.test(f.name ?? "")) throw new Error(`model ${m.id}: file name ${JSON.stringify(f.name)} is not a plain name`);
      if (!HEX64.test(f.sha256 ?? "")) throw new Error(`model ${m.id}: ${f.name} has no pinned SHA-256`);
      out.push({ model: m.id, dir: m.sha256, name: f.name, url: f.url, sha256: f.sha256, bytes: f.bytes });
    }
  }
  return out;
}

/** Fills `store` from the lock; with `verify`, files already there are hashed again. */
export async function fillStore(store, { lock = JSON.parse(readFileSync(LOCK, "utf8")), verify = false, fetchFn = fetch, log = () => {} } = {}) {
  if (!isAbsolute(store)) throw new Error("--store must be an absolute path");
  for (const f of lockFiles(lock)) {
    const dir = join(store, f.dir);
    const dest = join(dir, f.name);
    const label = `${f.model}/${f.name}`;
    if (existsSync(dest)) {
      if (verify) {
        // A completed store's folders are 0555: a mismatched file could not be removed.
        chmodSync(dir, 0o755);
        await verifyFile(dest, f.sha256, label);
      }
      continue;
    }
    mkdirSync(dir, { recursive: true });
    chmodSync(dir, 0o755);
    log(`fetching ${label} (${f.bytes} bytes)`);
    await fetchPinned(f.url, dest, f.sha256, { fetchFn, label, bytes: f.bytes });
    chmodSync(dest, 0o444);
  }
  for (const d of new Set(lockFiles(lock).map((f) => f.dir))) chmodSync(join(store, d), 0o555);
}

if (process.argv[1] !== undefined && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const at = args.indexOf("--store");
  if (at < 0 || !args[at + 1]) {
    console.error("usage: node scripts/e2e/speech-models.mjs --store <dir> [--verify]");
    process.exit(2);
  }
  await fillStore(args[at + 1], { verify: args.includes("--verify"), log: (m) => console.log(m) });
  console.log("model store ready");
}
