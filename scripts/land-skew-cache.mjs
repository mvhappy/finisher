// The client gates' skew builds in the merge queue, kept across landings (#317): the previous
// client (build-skew-client.mjs, from the commit third_party/skew-client.json pins) and the two
// servers one synthetic model step ahead (build-skew-next.mjs). Building them takes about half an
// hour, and they depend on the pins and their recipe, not on the range a batch lands, so a batch
// that changes Rust reuses them.
//
// Key (skewKey): the pin file, the model schema's version and reader floor (the synthetic step is
// one past them), the wire protocol version, the build scripts, the toolchain file, the synthetic
// op's source, every line of crates/ that gates the synthetic step (`test-skew`, `test_skew`), the
// dependency pins (Cargo.lock, pnpm-lock.yaml, the submodules' commits), what cargo builds with
// (buildContext: the compiler it selects, every cargo config it reads, the CARGO_* and RUST*
// environment) and the caller's `extra` (land-client-gates.mjs: the export surface of this tree's
// addon and wasm bindings, so a landed export change is a new key, not a key whose entries this
// tree's JS cannot load). Of the environment, every CARGO_* and RUST* variable counts but ENV_NOISE
// (where cargo builds, how many jobs, how it prints and logs) and ENV_SECRET (tokens, credentials:
// never hashed, never logged), and the C build variables. Nothing else (the owner's choice, #317, over rebuilding on every Rust
// change): a Rust change that moves none of these is tested against the servers one step ahead of
// the last key change. preview.yml's CI cache keys by the Rust sources instead.
//
// The pinned client is built in the pinned commit's own tree, so its entry (`client-<key>`) is keyed
// by the pin, its recipe, that tree's toolchain file with the compiler it resolves to, and the
// build environment (clientKey); a change that rebuilds the servers one step ahead does not
// rebuild it.
//
// Each build of the servers one step ahead is its own entry, `next-<key>-<builtFrom>` (the commit
// it was built from), so the build of a batch that does not land never takes the place of a landed
// one (#1047 measured 18 misses in 19 checks when one entry per key was overwritten or removed by
// every red batch). A hit is the most recently used entry of the key that the caller's `accept`
// passes (land-client-gates.mjs: built from a commit that has landed, LAND_BASE or an ancestor).
//
// No lock (#1047 review: each lock design admitted two writers somewhere). Correctness rests on two
// things only: an entry is written whole in a temporary dir and appears by one rename, and is
// never changed after (it is replaced or removed whole); and a reader copies an entry into a
// staging dir of its own and uses the copy only when every file in it matches the copied stamp
// (sha256, no more and no fewer files). A remove or replace racing the copy makes a miss, never a
// bad hit. Only the writer (the merge runner, `write`) stores, prunes and removes; other checks
// read. Prune keeps, of each kind, KEEP entries: the current key's landed builds first, then the
// most recently used; a build that does not make that cut is used from staging but not stored.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";

export const CACHE_VERSION = 3;
/** Entries kept per kind: the newest landed builds of the current key first, then the most recently used. */
export const KEEP = 3;
export const CLASSES = Object.freeze(["additive", "breaking"]);
export const SCHEMA_FILE = "packages/core-types/schema/fin-core.schema.json";
export const PROTOCOL_FILE = "packages/contracts/src/index.ts";
/** The pin and the recipe: hashed whole. */
export const KEY_FILES = Object.freeze([
  "third_party/skew-client.json", "scripts/build-skew-client.mjs", "scripts/build-skew-next.mjs", "scripts/build-wasm.mjs",
  "scripts/check-skew-pin.mjs", "scripts/land-skew-cache.mjs", "rust-toolchain.toml", "crates/fin-core/src/ops/skew_probe.rs",
]);
/** The pinned client's own inputs in this tree (it is built from the pinned commit's sources). */
export const CLIENT_KEY_FILES = Object.freeze(["third_party/skew-client.json", "scripts/build-skew-client.mjs", "scripts/check-skew-pin.mjs", "scripts/land-skew-cache.mjs"]);
/** The tree's dependency pins the servers one step ahead build with: hashed whole. */
export const LOCK_FILES = Object.freeze(["Cargo.lock", "pnpm-lock.yaml"]);
/** CARGO_* and RUST* variables that do not change what is built (where, how many jobs, how it prints). */
export const ENV_NOISE = /^(CARGO_TARGET_DIR|CARGO_BUILD_JOBS|CARGO_INCREMENTAL|CARGO_PROFILE_.+_INCREMENTAL|CARGO_TERM_.+|CARGO_HOME|CARGO_MAKEFLAGS|CARGO_LOG|RUST_LOG|RUST_BACKTRACE|RUST_LIB_BACKTRACE|RUST_TEST_THREADS|RUST_MIN_STACK|RUSTUP_HOME)$/;
/** Variables never hashed nor logged: registry tokens and other credentials. */
export const ENV_SECRET = /(TOKEN|SECRET|PASSWORD|CREDENTIAL)/i;
/** Other variables the C builds of the codec crates read. */
const C_ENV = /^(CC|CXX|CFLAGS|CXXFLAGS|CPPFLAGS|LDFLAGS|AR|NASM)$/;

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
const fileHash = (p) => (existsSync(p) ? sha256(readFileSync(p)) : "-");

/** The compiler cargo selects in `dir` under `env`: RUSTC / CARGO_BUILD_RUSTC, else rustc as rustup resolves it there; its `-vV` and rustup's active toolchain. */
export function rustcVersion(dir, env = process.env) {
  const exe = env.RUSTC || env.CARGO_BUILD_RUSTC || "rustc";
  const r = spawnSync(exe, ["-vV"], { cwd: dir, env, encoding: "utf8" });
  const v = r.status === 0 ? r.stdout.trim() : `${exe} -vV failed: ${r.error?.code ?? r.status}`;
  const t = spawnSync("rustup", ["show", "active-toolchain"], { cwd: dir, env, encoding: "utf8" });
  return `${exe}\n${v}\n${t.status === 0 ? t.stdout.trim() : "-"}`;
}

/** Every cargo config cargo reads building in `dir`: .cargo/config[.toml] from `dir` up to /, then CARGO_HOME's; with contents. */
export function cargoConfigs(dir, env = process.env) {
  const out = [];
  const seen = new Set();
  const top = resolve(dir);
  // A config inside the tree by its path in the tree (every checkout keys alike), one outside by its own.
  const label = (p) => (p.startsWith(`${top}/`) ? relative(top, p) : p);
  const add = (d) => {
    for (const f of ["config", "config.toml"]) {
      const p = join(d, f);
      if (!seen.has(p) && existsSync(p)) seen.add(p), out.push(`${label(p)} ${fileHash(p)}`);
    }
  };
  for (let d = resolve(dir); ; d = dirname(d)) {
    add(join(d, ".cargo"));
    if (dirname(d) === d) break;
  }
  add(env.CARGO_HOME || join(homedir(), ".cargo"));
  return out.join("\n");
}

/** What cargo builds with in `dir`: the compiler it selects, the configs it reads, the CARGO_ and RUST environment and the C build variables. */
export function buildContext(dir, env = process.env, toolchain = rustcVersion) {
  const vars = Object.keys(env).filter((k) => !ENV_SECRET.test(k) && ((/^(CARGO_|RUST)/.test(k) && !ENV_NOISE.test(k)) || C_ENV.test(k))).sort().map((k) => `${k}=${env[k]}`);
  return `compiler\n${toolchain(dir, env)}\nconfigs\n${cargoConfigs(dir, env)}\nenv\n${vars.join("\n")}\n`;
}

/** The submodules' pinned commits (gitlinks) of the checkout at `root`, sorted; "" outside a repository. */
export function gitlinks(root) {
  const r = spawnSync("git", ["ls-files", "-s"], { cwd: root, encoding: "utf8", maxBuffer: 1 << 26 });
  if (r.status !== 0) return "";
  return r.stdout.split("\n").filter((l) => l.startsWith("160000 ")).map((l) => l.replace(/\t/, " ")).sort().join("\n");
}

/**
 * The pinned tree's toolchain: its rust-toolchain.toml (from the commit, in the repository at
 * `root`) and the compiler that channel resolves to (`rustup run <channel> rustc -vV`), as its build
 * runs there with that file.
 */
export function pinnedToolchain(root, commit, env = process.env) {
  const file = spawnSync("git", ["show", `${commit}:rust-toolchain.toml`], { cwd: root, encoding: "utf8" });
  const text = file.status === 0 ? file.stdout : "-";
  const channel = /^\s*channel\s*=\s*"([^"]+)"/m.exec(text)?.[1];
  const r = channel ? spawnSync("rustup", ["run", channel, "rustc", "-vV"], { cwd: root, env, encoding: "utf8" }) : null;
  return `${sha256(text)}\n${channel ?? "-"}\n${r?.status === 0 ? r.stdout.trim() : `rustc -vV failed: ${r?.error?.code ?? r?.status ?? "no channel"}`}`;
}

/** The cache key of the pinned client's build at `commit`. */
export function clientKey(root, commit, { env = process.env, toolchain = rustcVersion, pinned = pinnedToolchain, buildDir = root } = {}) {
  const h = createHash("sha256").update(`land-skew-cache ${CACHE_VERSION} client ${commit}\n`);
  for (const f of CLIENT_KEY_FILES) h.update(`${f} ${fileHash(join(root, f))}\n`);
  h.update(`pinned toolchain\n${pinned(root, commit, env)}\n`);
  // The pinned tree's own cargo config (from the commit), and those cargo reads above where it is
  // built (`buildDir`, the step's target dir: the old tree is checked out under it) and CARGO_HOME's.
  for (const f of [".cargo/config", ".cargo/config.toml"]) {
    const own = spawnSync("git", ["show", `${commit}:${f}`], { cwd: root, encoding: "utf8" });
    h.update(`pinned ${f} ${own.status === 0 ? sha256(own.stdout) : "-"}\n`);
  }
  h.update(buildContext(buildDir, env, toolchain));
  return h.digest("hex");
}

/** The cache key of the tree at `root` (the servers one step ahead); `extra` is the caller's (the export surface). */
export function skewKey(root, { env = process.env, toolchain = rustcVersion, extra = "" } = {}) {
  const h = createHash("sha256").update(`land-skew-cache ${CACHE_VERSION}\n`);
  const schema = JSON.parse(readFileSync(join(root, SCHEMA_FILE), "utf8"));
  const [version, floor] = [schema["x-schemaVersion"], schema["x-minReaderSchema"]];
  if (!Number.isInteger(version) || !Number.isInteger(floor)) throw new Error(`land-skew-cache: ${SCHEMA_FILE} lacks x-schemaVersion or x-minReaderSchema`);
  const protocol = /\bPROTOCOL_VERSION\s*=\s*(\d+)/.exec(readFileSync(join(root, PROTOCOL_FILE), "utf8"))?.[1];
  if (protocol === undefined) throw new Error(`land-skew-cache: ${PROTOCOL_FILE} has no PROTOCOL_VERSION`);
  h.update(`schema ${version} ${floor}\nprotocol ${protocol}\n`);
  for (const f of [...KEY_FILES, ...LOCK_FILES]) h.update(`${f} ${fileHash(join(root, f))}\n`);
  h.update(`gitlinks\n${gitlinks(root)}\n`);
  h.update(buildContext(root, env, toolchain));
  h.update(`extra\n${extra}\n`);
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

/** A fault of the cache's storage (the disk, not the branch): the caller reports it as the machine's. */
export class CacheFault extends Error {}
const STORAGE = new Set(["ENOSPC", "EDQUOT", "EIO", "EROFS", "EMFILE", "ENFILE", "EACCES", "EPERM"]);
/** Runs `fn`, turning a storage error into a CacheFault. */
export function cacheOp(what, fn) {
  try {
    return fn();
  } catch (e) {
    if (e instanceof CacheFault || !STORAGE.has(e?.code)) throw e;
    throw new CacheFault(`land-skew-cache: ${what}: ${e.code} (${e.message}): the queue machine's disk, not this branch`);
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

/** What the harness reads under CARGO_TARGET_DIR (packages/preview/harness/skew.ts): the servers one step ahead. */
export function nextParts() {
  return CLASSES.flatMap((c) => [`skew-next/${c}/addon`, `skew-next/${c}/client`]);
}
/** The pinned client's build for `commit` (none for a null pin). */
export function clientParts(commit) {
  return commit ? [`skew-client/${commit}/built.json`, `skew-client/${commit}/src/packages/preview/src`, `skew-client/${commit}/src/packages/preview/dist`] : [];
}
/** Everything the harness reads, for a pinned `commit` (or null). */
export const parts = (commit) => [...nextParts(), ...clientParts(commit)];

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

/** Why the entry (or copy) at `entry` cannot serve `key` with `list` (its parts), or null when it can. */
export function problem(entry, key, list) {
  try {
    const stamp = readStamp(entry);
    if (stamp === null) return "no readable stamp.json";
    if (stamp.version !== CACHE_VERSION || stamp.key !== key) return "its stamp names another key";
    for (const p of list) if (!existsSync(join(entry, p))) return `${p} is missing`;
    const want = Object.keys(stamp.files ?? {}).sort();
    const have = files(entry).filter((f) => f !== "stamp.json");
    // A link's text says nothing of what it points at: an entry holds none.
    const link = have.find((f) => lstatSync(join(entry, f)).isSymbolicLink());
    if (link) return `${link} is a link`;
    if (want.join("\n") !== have.join("\n")) return "its files are not the ones the stamp lists";
    for (const f of want) if (digest(join(entry, f)) !== stamp.files[f]) return `${f} changed since it was stored`;
    return null;
  } catch (e) {
    return `it could not be read whole (${e.code ?? e.message})`;
  }
}

/** An entry's dir name: `next-<key>-<builtFrom>` (one per commit a build came from) or `client-<key>`. */
export const entryName = (kind, key, builtFrom = null) => (kind === "next" ? `next-${key}-${builtFrom ?? "none"}` : `client-${key}`);

/**
 * Stores `list` as built under `target` as the entry `name` (the writer only); its path. Written
 * whole to a temporary dir, then renamed in; an entry of that name that does not `keep` (serve) is
 * removed first, so a rejected entry never comes back in place of the fresh output.
 */
export function store(cacheDir, name, target, list, stampExtra = {}, { keep = () => false, hooks = {} } = {}) {
  return cacheOp(`storing ${name}`, () => {
    mkdirSync(cacheDir, { recursive: true });
    const tmp = mkdtempSync(join(cacheDir, ".tmp-"));
    try {
      for (const p of list) {
        if (!existsSync(join(target, p))) throw new Error(`land-skew-cache: the build left no ${p} under ${target}`);
        mkdirSync(dirname(join(tmp, p)), { recursive: true });
        cpSync(join(target, p), join(tmp, p), { recursive: true, verbatimSymlinks: true });
      }
      const sums = Object.fromEntries(files(tmp).map((f) => [f, digest(join(tmp, f))]));
      writeFileSync(join(tmp, "stamp.json"), `${JSON.stringify({ version: CACHE_VERSION, ...stampExtra, at: new Date().toISOString(), files: sums }, null, 1)}\n`);
      const entry = join(cacheDir, name);
      if (existsSync(entry)) {
        if (keep(entry)) {
          rmSync(tmp, { recursive: true, force: true });
          return entry;
        }
        try {
          rmSync(entry, { recursive: true, force: true });
        } catch (e) {
          // Another writer renamed its entry in while this one was being removed: the rename below keeps it.
          if (e.code !== "ENOTEMPTY" && e.code !== "ENOENT") throw e;
        }
      }
      hooks.beforeRename?.(entry);
      try {
        renameSync(tmp, entry);
      } catch (e) {
        // Another writer published this name meanwhile: keep its entry, discard this one.
        if (e.code !== "ENOTEMPTY" && e.code !== "EEXIST") throw e;
        rmSync(tmp, { recursive: true, force: true });
      }
      return entry;
    } catch (e) {
      rmSync(tmp, { recursive: true, force: true });
      throw e;
    }
  });
}

/** Puts `list` from `from` under `target` (what was under each part's top dir goes first). */
export function materialize(from, target, list) {
  cacheOp(`copying from ${from}`, () => {
    for (const top of new Set(list.map((p) => p.split("/")[0]))) rmSync(join(target, top), { recursive: true, force: true });
    for (const p of list) {
      mkdirSync(dirname(join(target, p)), { recursive: true });
      cpSync(join(from, p), join(target, p), { recursive: true, verbatimSymlinks: true });
    }
  });
}

/**
 * Copies the entry at `entry` into the fresh dir `into` and checks the copy against its own copied
 * stamp: null when the copy serves `key`, else why not. Any failure is a miss (the entry removed or
 * replaced meanwhile, a full disk): the reader's path never fails a check, it rebuilds.
 */
export function copyVerified(entry, into, key, list) {
  try {
    cpSync(entry, into, { recursive: true, verbatimSymlinks: true });
  } catch (e) {
    rmSync(into, { recursive: true, force: true });
    return `it could not be copied whole (${e.code ?? e.message})`;
  }
  return problem(into, key, list);
}

/**
 * Keeps, of each kind, `keep` entries: `first` ones (the current key's landed builds) before the
 * rest, each group newest use first; removes the others, entries without a stamp, stale temporary
 * dirs, and anything of another layout. An `incoming` entry (about to be stored) is ranked with its
 * own kind, once, as the newest: room is made for it only when it makes the cut itself (`admit`).
 */
export function prune(cacheDir, { keep = KEEP, first = () => false, now = Date.now(), incoming = null } = {}) {
  return cacheOp("pruning the cache", () => {
    const removed = [];
    removed.admit = true;
    if (!existsSync(cacheDir)) return removed;
    const kinds = { next: [], client: [] };
    // Another writer may remove or replace an entry at any point here: one gone meanwhile is skipped.
    const gone = (e) => e?.code === "ENOENT" || e?.code === "ENOTEMPTY";
    const drop = (name) => {
      try {
        rmSync(join(cacheDir, name), { recursive: true, force: true });
        removed.push(name);
      } catch (e) {
        if (!gone(e)) throw e;
      }
    };
    const mtime = (p) => {
      try {
        return statSync(p).mtimeMs;
      } catch (e) {
        if (gone(e)) return null;
        throw e;
      }
    };
    for (const name of readdirSync(cacheDir)) {
      const p = join(cacheDir, name);
      if (name.startsWith(".tmp-")) {
        const t = mtime(p);
        if (t !== null && now - t > 86_400_000) drop(name);
        continue;
      }
      const kind = name.startsWith("next-") ? "next" : name.startsWith("client-") ? "client" : null;
      if (kind === null) {
        drop(name);
        continue;
      }
      const used = mtime(join(p, "stamp.json"));
      if (used === null) {
        // Without a stamp (another writer removing it, or a leftover): garbage once it is an hour old.
        const t = mtime(p);
        if (t !== null && now - t > 3_600_000) drop(name);
        continue;
      }
      if (name !== incoming?.name) kinds[kind].push({ name, used, first: first(name, readStamp(p)) });
    }
    if (incoming) kinds[incoming.kind].push({ name: incoming.name, used: Infinity, first: incoming.first, incoming: true });
    for (const list of Object.values(kinds)) {
      list.sort((a, b) => Number(b.first) - Number(a.first) || b.used - a.used);
      const out = list.slice(keep);
      if (out.some((e) => e.incoming)) {
        removed.admit = false;
        continue;
      }
      for (const e of out) drop(e.name);
    }
    return removed;
  });
}

/**
 * Removes the entry at `entry` only when it is itself bad, never one a run failed to copy (its own
 * disk, or another writer replacing it): the source is checked again first. True when it went.
 */
export function removeIfBad(entry, key, list) {
  if (problem(entry, key, list) === null) return false;
  try {
    rmSync(entry, { recursive: true, force: true });
  } catch {} // removed or replaced by another writer meanwhile
  return true;
}

const touch = (entry) => {
  try {
    const now = new Date();
    utimesSync(join(entry, "stamp.json"), now, now);
  } catch {} // the entry may be gone already; its use is only a hint for prune
};

/**
 * The skew builds under `target`, each part from the cache when it can serve: the servers one step
 * ahead from the most recently used `next` entry of the key that the caller's `accept(copy, stamp)`
 * passes (null, or why not), the pinned client from its `client` entry. Each hit is a verified copy
 * in a staging dir of this run's own (copyVerified). What no entry serves is built (`buildClient()`,
 * `buildNext()`; they fill `target`), and, when `write`, stored and the cache pruned. Then
 * `cleanup()` (the builds' leftovers, also after a failed build) and the parts put under `target`
 * from the staging dir. A fault of the cache's disk throws CacheFault (the machine's); a failed
 * build throws what it threw. Returns {hit, clientHit, key, entry, clientEntry}.
 */
export function restoreOrBuild({ root, cacheDir, target, commit, buildNext, buildClient, cleanup = () => {}, accept = () => null, landed = () => true, builtFrom = null, write = true, log = console.log, keys = {} }) {
  const key = keys.next ?? skewKey(root);
  const ckey = commit ? (keys.client ?? clientKey(root, commit, { buildDir: target })) : null;
  const first = (name, stamp) => name.startsWith(`next-${key}-`) && stamp?.key === key && landed(stamp);
  // Staging dirs of runs killed mid-copy (kill -9 skips the finally below) go after a day.
  try {
    for (const n of existsSync(target) ? readdirSync(target) : []) {
      if (n.startsWith(".skew-stage-") && Date.now() - statSync(join(target, n)).mtimeMs > 86_400_000) rmSync(join(target, n), { recursive: true, force: true });
    }
  } catch {} // a leftover is only space; the run goes on
  const stage = cacheOp("making a staging dir", () => (mkdirSync(target, { recursive: true }), mkdtempSync(join(target, ".skew-stage-"))));
  let copies = 0;
  try {
    if (write) prune(cacheDir, { first });
    let names = [];
    try {
      names = existsSync(cacheDir) ? readdirSync(cacheDir) : [];
    } catch (e) {
      log(`land-skew-cache: the cache could not be listed (${e.code ?? e.message}): building`);
    }
    const used = (n) => {
      try {
        return statSync(join(cacheDir, n, "stamp.json")).mtimeMs;
      } catch {
        return 0;
      }
    };
    let next = null;
    for (const n of names.filter((x) => x.startsWith(`next-${key}-`)).sort((a, b) => used(b) - used(a))) {
      const copy = join(stage, `next-${copies++}`);
      const bad = copyVerified(join(cacheDir, n), copy, key, nextParts());
      const why = bad ?? accept(copy, readStamp(copy));
      if (why === null) {
        next = { name: n, copy };
        break;
      }
      log(`land-skew-cache: ${key.slice(0, 12)} entry not used (${n.slice(-12)}: ${why})`);
      if (bad !== null && write) removeIfBad(join(cacheDir, n), key, nextParts());
    }
    let client = null;
    if (ckey) {
      const n = entryName("client", ckey);
      if (names.includes(n)) {
        const copy = join(stage, "client");
        const bad = copyVerified(join(cacheDir, n), copy, ckey, clientParts(commit));
        if (bad === null) client = { name: n, copy };
        else log(`land-skew-cache: the pinned client's entry is not used (${bad})`);
      }
    }
    for (const h of [next, client]) if (h) touch(join(cacheDir, h.name));
    const clientOk = !ckey || client !== null;
    const nextHit = next !== null;
    log(`land-skew-cache: ${next ? `hit ${key.slice(0, 12)} (${next.name})` : `miss ${key.slice(0, 12)}: building the servers one step ahead`}; ${ckey ? (client ? "pinned client: hit" : "pinned client: miss, building it") : "no pinned client"}${write ? "" : " (reading only)"}`);
    const out = { next: next ? join(cacheDir, next.name) : null, client: client ? join(cacheDir, client.name) : null };
    try {
      if (!clientOk) buildClient();
      if (!next) buildNext();
      if (!next) {
        const copy = join(stage, "next-built");
        materialize(target, copy, nextParts());
        next = { copy };
        const name = entryName("next", key, builtFrom);
        if (write && prune(cacheDir, { first, incoming: { kind: "next", name, first: landed({ builtFrom }) } }).admit) {
          out.next = store(cacheDir, name, target, nextParts(), { kind: "next", key, builtFrom }, { keep: (e) => problem(e, key, nextParts()) === null && accept(e, readStamp(e)) === null });
        }
      }
      if (!clientOk) {
        const copy = join(stage, "client-built");
        materialize(target, copy, clientParts(commit));
        client = { copy };
        const name = entryName("client", ckey);
        if (write && prune(cacheDir, { first, incoming: { kind: "client", name, first: false } }).admit) {
          out.client = store(cacheDir, name, target, clientParts(commit), { kind: "client", key: ckey, commit }, { keep: (e) => problem(e, ckey, clientParts(commit)) === null });
        }
      }
      if (!nextHit || !clientOk) cleanup();
    } catch (e) {
      try {
        cleanup();
      } catch {}
      throw e;
    }
    materialize(next.copy, target, nextParts());
    if (ckey) materialize(client.copy, target, clientParts(commit));
    return { hit: nextHit && clientOk, clientHit: ckey ? clientOk : null, key, entry: out.next, clientEntry: out.client };
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}
