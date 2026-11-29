// The client gates' skew builds in the merge queue, kept across landings (#317): the previous
// client (build-skew-client.mjs, from the commit third_party/skew-client.json pins) and the two
// servers one synthetic model step ahead (build-skew-next.mjs). Building them takes about half an
// hour, and they depend on the pins and their recipe, not on the range a batch lands, so a batch
// that changes Rust reuses them.
//
// Key (skewKey): the pin file, the model schema's version and reader floor (the synthetic step is
// one past them), the wire protocol version, the build scripts, the toolchain file, the synthetic
// op's source and every line of crates/ that gates the synthetic step (`test-skew`, `test_skew`).
// Nothing else (the owner's choice, #317, over rebuilding on every Rust change): the servers one
// step ahead come from the tree of the batch that missed, so a Rust change that moves none of these
// is tested against them only once a key input moves. preview.yml's CI cache keys by the Rust
// sources instead; the two are not meant to match.
//
// A hit must also pass the caller's `accept` (land-client-gates.mjs): the commit the entry was
// built from has landed (an ancestor of HEAD: a rejected batch's builds are never reused), and the
// cached addon and wasm bindings export what this tree's own builds export (this tree's JS loads
// them; a new native function rebuilds them rather than failing every batch after it).
//
// Layout: <cache>/<key>/ holds what the harness reads, at the paths it reads them under
// CARGO_TARGET_DIR (parts()), and stamp.json, written last: the key, the commit it was built from,
// and every file's SHA-256. An entry is used only when its stamp matches the key and every file
// (no more, no fewer) its hash; otherwise it is removed and rebuilt. Entries appear by rename, so
// a reader never sees half of one; the KEEP most recently used stay, the others go. Checks that
// share the cache dir take turns on it (a lock file holding the pid; a dead holder's lock is taken
// over); the builds themselves run outside the lock.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { closeSync, cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, readlinkSync, renameSync, rmSync, statSync, utimesSync, writeFileSync, writeSync } from "node:fs";
import { dirname, join, relative } from "node:path";

export const CACHE_VERSION = 1;
/** Entries kept: the current key and the two before it (a pin moving back and forth, a revert). */
export const KEEP = 3;
export const CLASSES = Object.freeze(["additive", "breaking"]);
export const SCHEMA_FILE = "packages/core-types/schema/fin-core.schema.json";
export const PROTOCOL_FILE = "packages/contracts/src/index.ts";
/** The pin and the recipe: hashed whole. */
export const KEY_FILES = Object.freeze([
  "third_party/skew-client.json", "scripts/build-skew-client.mjs", "scripts/build-skew-next.mjs", "scripts/build-wasm.mjs",
  "scripts/check-skew-pin.mjs", "scripts/land-skew-cache.mjs", "rust-toolchain.toml", "crates/fin-core/src/ops/skew_probe.rs",
]);

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

/** The cache key of the tree at `root`. */
export function skewKey(root) {
  const h = createHash("sha256").update(`land-skew-cache ${CACHE_VERSION}\n`);
  const schema = JSON.parse(readFileSync(join(root, SCHEMA_FILE), "utf8"));
  const [version, floor] = [schema["x-schemaVersion"], schema["x-minReaderSchema"]];
  if (!Number.isInteger(version) || !Number.isInteger(floor)) throw new Error(`land-skew-cache: ${SCHEMA_FILE} lacks x-schemaVersion or x-minReaderSchema`);
  const protocol = /\bPROTOCOL_VERSION\s*=\s*(\d+)/.exec(readFileSync(join(root, PROTOCOL_FILE), "utf8"))?.[1];
  if (protocol === undefined) throw new Error(`land-skew-cache: ${PROTOCOL_FILE} has no PROTOCOL_VERSION`);
  h.update(`schema ${version} ${floor}\nprotocol ${protocol}\n`);
  for (const f of KEY_FILES) {
    const p = join(root, f);
    h.update(`${f} ${existsSync(p) ? sha256(readFileSync(p)) : "-"}\n`);
  }
  h.update(`gates\n${skewGates(root)}`);
  return h.digest("hex");
}

/** Every line of crates/ that names the synthetic step's features, with its file (no line numbers: other edits move them). */
export function skewGates(root) {
  const r = spawnSync("git", ["grep", "--no-index", "--exclude-standard", "-I", "-e", "test-skew", "-e", "test_skew", "--", "crates"], { cwd: root, encoding: "utf8", maxBuffer: 1 << 26 });
  if (r.error || (r.status !== 0 && r.status !== 1)) throw new Error(`land-skew-cache: git grep failed: ${r.error?.message ?? r.stderr}`);
  return r.stdout.split("\n").filter(Boolean).map((l) => l.trim()).sort().join("\n");
}

/** Exported names of a wasm-bindgen JS glue file: functions, consts, classes and their members (`Class.member`). */
export function jsSurface(text) {
  const out = new Set();
  for (const m of text.matchAll(/^export (?:async )?(?:function\*?|const|let|var) (\w+)/gm)) out.add(m[1]);
  const parts = text.split(/^(?=export )/m);
  for (const part of parts) {
    const c = /^export class (\w+)/.exec(part);
    if (!c) continue;
    out.add(c[1]);
    for (const m of part.matchAll(/^ {4}(?:static |get |set |async )?\*?(\w+)\s*\(/gm)) if (m[1] !== "constructor") out.add(`${c[1]}.${m[1]}`);
  }
  return [...out].sort();
}

/** Runs `fn` holding `<dir>/.lock` (O_EXCL, with the pid); a lock whose holder is gone is taken over. */
export function withLock(dir, fn, { waitMs = 600_000, alive = pidAlive } = {}) {
  mkdirSync(dir, { recursive: true });
  const lock = join(dir, ".lock");
  const until = Date.now() + waitMs;
  for (;;) {
    try {
      const fd = openSync(lock, "wx");
      writeSync(fd, String(process.pid));
      closeSync(fd);
      break;
    } catch (e) {
      if (e.code !== "EEXIST") throw e;
      let holder = NaN;
      try {
        holder = Number(readFileSync(lock, "utf8"));
      } catch {}
      if (!Number.isInteger(holder) || !alive(holder)) {
        rmSync(lock, { force: true });
        continue;
      }
      if (Date.now() > until) throw new Error(`land-skew-cache: ${lock} is held by pid ${holder} for over ${waitMs / 1000}s`);
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 500);
    }
  }
  try {
    return fn();
  } finally {
    rmSync(lock, { force: true });
  }
}

function pidAlive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return e.code === "EPERM";
  }
}

/** The entry's stamp, or null. */
export function readStamp(entry) {
  try {
    return JSON.parse(readFileSync(join(entry, "stamp.json"), "utf8"));
  } catch {
    return null;
  }
}

/** What the harness reads under CARGO_TARGET_DIR (packages/preview/harness/skew.ts), for a pinned `commit` (or null). */
export function parts(commit) {
  return [
    ...CLASSES.flatMap((c) => [`skew-next/${c}/addon`, `skew-next/${c}/client`]),
    ...(commit ? [`skew-client/${commit}/built.json`, `skew-client/${commit}/src/packages/preview/src`, `skew-client/${commit}/src/packages/preview/dist`] : []),
  ];
}

/** Every file under `dir` (links as their target text), relative, sorted. */
function files(dir) {
  const out = [];
  const walk = (d) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = join(d, e.name);
      if (e.isDirectory()) walk(p);
      else out.push(relative(dir, p).split("\\").join("/"));
    }
  };
  walk(dir);
  return out.sort();
}
const digest = (p) => (lstatSync(p).isSymbolicLink() ? sha256(`link ${readlinkSync(p)}`) : sha256(readFileSync(p)));

/** Why the entry at `entry` cannot serve `key` for `commit`, or null when it can. */
export function problem(entry, key, commit) {
  const stamp = readStamp(entry);
  if (stamp === null) return "no readable stamp.json";
  if (stamp.version !== CACHE_VERSION || stamp.key !== key) return "its stamp names another key";
  for (const p of parts(commit)) if (!existsSync(join(entry, p))) return `${p} is missing`;
  const want = Object.keys(stamp.files ?? {}).sort();
  const have = files(entry).filter((f) => f !== "stamp.json");
  if (want.join("\n") !== have.join("\n")) return "its files are not the ones the stamp lists";
  for (const f of want) if (digest(join(entry, f)) !== stamp.files[f]) return `${f} changed since it was stored`;
  return null;
}

/** Stores the parts built under `target` as the entry for `key`; its path. */
export function store(cacheDir, key, target, commit, builtFrom = null) {
  mkdirSync(cacheDir, { recursive: true });
  const tmp = mkdtempSync(join(cacheDir, ".tmp-"));
  try {
    for (const p of parts(commit)) {
      if (!existsSync(join(target, p))) throw new Error(`land-skew-cache: the build left no ${p} under ${target}`);
      mkdirSync(dirname(join(tmp, p)), { recursive: true });
      cpSync(join(target, p), join(tmp, p), { recursive: true, verbatimSymlinks: true });
    }
    const list = Object.fromEntries(files(tmp).map((f) => [f, digest(join(tmp, f))]));
    writeFileSync(join(tmp, "stamp.json"), `${JSON.stringify({ version: CACHE_VERSION, key, commit, builtFrom, at: new Date().toISOString(), files: list }, null, 1)}\n`);
    const entry = join(cacheDir, key);
    try {
      renameSync(tmp, entry);
    } catch (e) {
      if (!existsSync(join(entry, "stamp.json"))) throw e; // another check stored it first: keep that one
      rmSync(tmp, { recursive: true, force: true });
    }
    return entry;
  } catch (e) {
    rmSync(tmp, { recursive: true, force: true });
    throw e;
  }
}

/** Puts the entry's parts under `target` (what was there goes). */
export function materialize(entry, target, commit) {
  for (const top of ["skew-next", "skew-client"]) rmSync(join(target, top), { recursive: true, force: true });
  for (const p of parts(commit)) {
    mkdirSync(dirname(join(target, p)), { recursive: true });
    cpSync(join(entry, p), join(target, p), { recursive: true, verbatimSymlinks: true });
  }
}

/** Keeps the `keep` most recently used entries (and `current`); removes the rest and stale leftovers. */
export function prune(cacheDir, { keep = KEEP, current = null, now = Date.now() } = {}) {
  if (!existsSync(cacheDir)) return [];
  const removed = [];
  const entries = [];
  for (const name of readdirSync(cacheDir)) {
    const p = join(cacheDir, name);
    if (name.startsWith(".tmp-")) {
      if (now - statSync(p).mtimeMs > 86_400_000) rmSync(p, { recursive: true, force: true }), removed.push(name);
    } else if (existsSync(join(p, "stamp.json"))) entries.push({ name, used: statSync(join(p, "stamp.json")).mtimeMs });
    else rmSync(p, { recursive: true, force: true }), removed.push(name);
  }
  // Newest use first, the current key before all.
  entries.sort((a, b) => Number(b.name === current) - Number(a.name === current) || b.used - a.used);
  for (const e of entries.slice(keep)) {
    rmSync(join(cacheDir, e.name), { recursive: true, force: true });
    removed.push(e.name);
  }
  return removed;
}

/**
 * The skew builds under `target`: from the cache when an entry serves the tree's key and passes
 * `accept(entry, stamp)` (null, or why not), else `build()` (it fills `target`), stored, then
 * `cleanup()` (the build's own leftovers, also after a failed build) and the stored parts put back.
 * Returns {hit, key, entry}.
 */
export function restoreOrBuild({ root, cacheDir, target, commit, build, cleanup = () => {}, accept = () => null, builtFrom = null, log = console.log }) {
  const key = skewKey(root);
  const entry = join(cacheDir, key);
  const hit = withLock(cacheDir, () => {
    if (!existsSync(entry)) {
      log(`land-skew-cache: miss ${key.slice(0, 12)}: building the skew builds`);
      return false;
    }
    const why = problem(entry, key, commit) ?? accept(entry, readStamp(entry));
    if (why !== null) {
      log(`land-skew-cache: ${key.slice(0, 12)} is not used (${why}): rebuilding it`);
      rmSync(entry, { recursive: true, force: true });
      return false;
    }
    const now = new Date();
    utimesSync(join(entry, "stamp.json"), now, now);
    materialize(entry, target, commit);
    prune(cacheDir, { current: key });
    log(`land-skew-cache: hit ${key.slice(0, 12)} (${entry})`);
    return true;
  });
  if (hit) return { hit: true, key, entry };
  try {
    build();
    const stored = withLock(cacheDir, () => store(cacheDir, key, target, commit, builtFrom));
    cleanup();
    withLock(cacheDir, () => {
      materialize(stored, target, commit);
      prune(cacheDir, { current: key });
    });
    return { hit: false, key, entry: stored };
  } catch (e) {
    try {
      cleanup();
    } catch {}
    throw e;
  }
}
