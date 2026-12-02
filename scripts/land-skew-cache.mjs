// The client gates' skew builds in the merge queue, kept across landings (#317): the previous
// client (build-skew-client.mjs, from the commit third_party/skew-client.json pins) and the two
// servers one synthetic model step ahead (build-skew-next.mjs). Building them takes about half an
// hour, and they depend on the pins and their recipe, not on the range a batch lands, so a batch
// that changes Rust reuses them.
//
// Key (skewKey): the pin file, the model schema's version and reader floor (the synthetic step is
// one past them), the wire protocol version, the build scripts, the toolchain file, the synthetic
// op's source, every line of crates/ that gates the synthetic step (`test-skew`, `test_skew`), the
// dependency pins (Cargo.lock, pnpm-lock.yaml, .cargo/config.toml, the submodules' commits), the
// toolchain cargo runs (`rustc -vV`) and the build overrides in the environment (BUILD_ENV).
// Nothing else (the owner's choice, #317, over rebuilding on every Rust change): the servers one
// step ahead come from the tree of the batch that missed, so a Rust change that moves none of these
// is tested against them only once a key input moves. preview.yml's CI cache keys by the Rust
// sources instead; the two are not meant to match.
//
// The pinned client is built from the pinned commit's own sources, so no batch changes it: it has
// an entry of its own (`client-<key>`), keyed by the pin and its recipe only (clientKey), and a
// change that rebuilds the servers one step ahead does not rebuild it.
//
// The servers one step ahead come from the tree of the check that built them. Each build is its
// own entry, `next-<key>-<builtFrom>` (the commit it was built from), so the build of a batch that
// does not land never takes the place of a landed one (#1047 measured 18 misses in 19 checks when
// one entry per key was overwritten or removed by every red batch). A hit is the most recently used
// entry of the key that passes the caller's `accept` (land-client-gates.mjs): built from a commit
// that has landed (LAND_BASE or an ancestor of it), and the cached addon and wasm bindings export what this
// tree's own builds export (this tree's JS loads them; a new native function rebuilds them rather
// than failing every batch after it). An entry the caller refuses stays; prune keeps, of each kind,
// KEEP entries: the current key's landed builds first, then the most recently used.
//
// Layout: <cache>/<name>/ holds what the harness reads, at the paths it reads them under
// CARGO_TARGET_DIR (nextParts(), clientParts()), and stamp.json, written last: the kind, the key,
// the commit it was built from (or the pin), and every file's SHA-256. An entry is used only when
// its stamp matches the key and every file (no more, no fewer) its hash; otherwise it is removed.
// Entries appear by rename, so a reader never sees half of one. Checks that share the cache dir
// take turns on it: an flock(2) on <cache>/.lock, held by a perl child for the whole critical
// section and dropped by the kernel when its holder dies; the builds themselves run outside it.
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { closeSync, cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, readlinkSync, renameSync, rmSync, statSync, utimesSync, writeFileSync, writeSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";

export const CACHE_VERSION = 2;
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

const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

/** The pinned client's own inputs in this tree (it is built from the pinned commit's sources). */
export const CLIENT_KEY_FILES = Object.freeze(["third_party/skew-client.json", "scripts/build-skew-client.mjs", "scripts/check-skew-pin.mjs", "rust-toolchain.toml"]);

/** The tree's dependency pins the servers one step ahead build with: hashed whole. */
export const LOCK_FILES = Object.freeze(["Cargo.lock", "pnpm-lock.yaml", ".cargo/config.toml"]);
/** Environment that changes what cargo and the C builds make, whatever the sources say. */
export const BUILD_ENV = /^(RUSTC|RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER|CARGO_BUILD_RUSTC|CARGO_BUILD_RUSTC_WRAPPER|RUSTFLAGS|RUSTDOCFLAGS|CARGO_ENCODED_RUSTFLAGS|CARGO_BUILD_RUSTFLAGS|CARGO_PROFILE_.+|CARGO_TARGET_.+_RUSTFLAGS|CARGO_TARGET_.+_LINKER|RUSTUP_TOOLCHAIN|CC|CXX|CFLAGS|CXXFLAGS|LDFLAGS|AR)$/;

/**
 * The compiler cargo selects in `root`: RUSTC (or CARGO_BUILD_RUSTC) when set, else rustc as rustup
 * resolves it there (RUSTUP_TOOLCHAIN, an override, rust-toolchain.toml); its `-vV`, and the
 * toolchain rustup names. `.cargo/config.toml`'s build.rustc is keyed with that file.
 */
export function rustcVersion(root, env = process.env) {
  const exe = env.RUSTC || env.CARGO_BUILD_RUSTC || "rustc";
  const r = spawnSync(exe, ["-vV"], { cwd: root, env, encoding: "utf8" });
  const v = r.status === 0 ? r.stdout.trim() : `${exe} -vV failed: ${r.error?.code ?? r.status}`;
  const t = spawnSync("rustup", ["show", "active-toolchain"], { cwd: root, env, encoding: "utf8" });
  return `${exe}\n${v}\n${t.status === 0 ? t.stdout.trim() : "-"}`;
}

/** The submodules' pinned commits (gitlinks) of the checkout at `root`, sorted; "" outside a repository. */
export function gitlinks(root) {
  const r = spawnSync("git", ["ls-files", "-s"], { cwd: root, encoding: "utf8", maxBuffer: 1 << 26 });
  if (r.status !== 0) return "";
  return r.stdout.split("\n").filter((l) => l.startsWith("160000 ")).map((l) => l.replace(/\t/, " ")).sort().join("\n");
}

/** What the build environment adds to a key: the effective toolchain and the build overrides set. */
function buildEnvKey(root, env, toolchain) {
  const vars = Object.keys(env).filter((k) => BUILD_ENV.test(k)).sort().map((k) => `${k}=${env[k]}`);
  return `toolchain ${toolchain(root, env)}\nenv\n${vars.join("\n")}\n`;
}

/** The cache key of the pinned client's build: the pin, its recipe and the build environment. */
export function clientKey(root, { env = process.env, toolchain = rustcVersion } = {}) {
  const h = createHash("sha256").update(`land-skew-cache ${CACHE_VERSION} client\n`);
  for (const f of CLIENT_KEY_FILES) {
    const p = join(root, f);
    h.update(`${f} ${existsSync(p) ? sha256(readFileSync(p)) : "-"}\n`);
  }
  h.update(buildEnvKey(root, env, toolchain));
  return h.digest("hex");
}

/** The cache key of the tree at `root` (the servers one step ahead). */
export function skewKey(root, { env = process.env, toolchain = rustcVersion } = {}) {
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
  for (const f of LOCK_FILES) {
    const p = join(root, f);
    h.update(`${f} ${existsSync(p) ? sha256(readFileSync(p)) : "-"}\n`);
  }
  h.update(`gitlinks\n${gitlinks(root)}\n`);
  h.update(buildEnvKey(root, env, toolchain));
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

/** A fault of the cache's storage or its lock (the disk, not the branch): the caller reports it as the machine's. */
export class CacheFault extends Error {}
const STORAGE = new Set(["ENOSPC", "EDQUOT", "EIO", "EROFS", "EMFILE", "ENFILE"]);
/** Runs `fn`, turning a storage error into a CacheFault. */
export function cacheOp(what, fn) {
  try {
    return fn();
  } catch (e) {
    if (e instanceof CacheFault || !STORAGE.has(e?.code)) throw e;
    throw new CacheFault(`land-skew-cache: ${what}: ${e.code} (${e.message}): the queue machine's disk, not this branch`);
  }
}

/**
 * The lock holder: a perl child that takes flock(2) on the lock file, prints "locked", and keeps the
 * lock until its stdin closes (this process ends or releases it) or it is killed. The kernel drops
 * a lock whose holder is gone, so there is no takeover and no PID file (#1047 review: a PID-file
 * lock admitted two writers when a waiter removed a lock being written or being reclaimed).
 */
const HOLDER = 'use Fcntl qw(:flock); open(my $f, ">>", $ARGV[0]) or exit 2; flock($f, LOCK_EX) or exit 3; $| = 1; print "locked\\n"; <STDIN>; exit 0;';

/**
 * Runs `fn` holding an exclusive flock on `<dir>/.lock` for the whole call. A lock not had within
 * `waitMs` is a CacheFault (the machine's); so is a fault of the cache's storage inside `fn`.
 */
export function withLock(dir, fn, { waitMs = 600_000, poll = 50 } = {}) {
  cacheOp("making the cache dir", () => mkdirSync(dir, { recursive: true }));
  const lock = join(dir, ".lock");
  const ack = cacheOp("making the lock's ack file", () => mkdtempSync(join(tmpdir(), "land-skew-lock-")));
  const out = openSync(join(ack, "out"), "w");
  const child = spawn("perl", ["-e", HOLDER, lock], { stdio: ["pipe", out, "ignore"] });
  closeSync(out);
  const release = () => {
    try {
      child.stdin.destroy();
    } catch {}
    try {
      process.kill(child.pid, "SIGTERM");
    } catch {}
    rmSync(ack, { recursive: true, force: true });
  };
  try {
    const tries = Math.max(1, Math.ceil(waitMs / poll));
    for (let i = 0; ; i++) {
      if (readFileSync(join(ack, "out"), "utf8").includes("locked")) break;
      if (child.exitCode !== null || child.signalCode !== null) throw new CacheFault(`land-skew-cache: the lock holder for ${lock} exited (${child.exitCode ?? child.signalCode})`);
      if (child.pid === undefined) throw new CacheFault(`land-skew-cache: perl did not start to hold ${lock}`);
      if (i >= tries) throw new CacheFault(`land-skew-cache: ${lock} was not had within ${waitMs / 1000}s (another check holds it)`);
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, poll);
    }
  } catch (e) {
    release();
    throw e;
  }
  try {
    return cacheOp(`working in ${dir}`, fn);
  } finally {
    release();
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

/** Why the entry at `entry` cannot serve `key` with `list` (its parts), or null when it can. */
export function problem(entry, key, list) {
  const stamp = readStamp(entry);
  if (stamp === null) return "no readable stamp.json";
  if (stamp.version !== CACHE_VERSION || stamp.key !== key) return "its stamp names another key";
  for (const p of list) if (!existsSync(join(entry, p))) return `${p} is missing`;
  const want = Object.keys(stamp.files ?? {}).sort();
  const have = files(entry).filter((f) => f !== "stamp.json");
  if (want.join("\n") !== have.join("\n")) return "its files are not the ones the stamp lists";
  for (const f of want) if (digest(join(entry, f)) !== stamp.files[f]) return `${f} changed since it was stored`;
  return null;
}

/**
 * An entry's directory name: `next-<key>-<builtFrom>` (one per commit a build came from, so a later
 * build never takes the place of an earlier one) or `client-<key>`.
 */
export const entryName = (kind, key, builtFrom = null) => (kind === "next" ? `next-${key}-${builtFrom ?? "none"}` : `client-${key}`);

/**
 * Stores `list` as built under `target` as the entry `name`; its path. Copied first to a temporary
 * dir, then renamed in. An entry already there stays only when `keep(entry)` says it may serve
 * (another check stored a good one first); otherwise it is replaced by this build (#1047: a rejected
 * entry of the same name must not come back in place of the fresh output).
 */
export function store(cacheDir, name, target, list, stampExtra = {}, { keep = () => false } = {}) {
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
        rmSync(entry, { recursive: true, force: true });
      }
      renameSync(tmp, entry);
      return entry;
    } catch (e) {
      rmSync(tmp, { recursive: true, force: true });
      throw e;
    }
  });
}

/** Puts `list` from the entry under `target` (what was under each part's top dir goes first). */
export function materialize(entry, target, list) {
  cacheOp(`copying ${entry}`, () => {
    for (const top of new Set(list.map((p) => p.split("/")[0]))) rmSync(join(target, top), { recursive: true, force: true });
    for (const p of list) {
      mkdirSync(dirname(join(target, p)), { recursive: true });
      cpSync(join(entry, p), join(target, p), { recursive: true, verbatimSymlinks: true });
    }
  });
}

/**
 * Keeps, of each kind, `keep` entries: `first` ones (the current key's landed builds) before the
 * rest, each group newest use first; removes the others, entries without a stamp, stale leftovers,
 * and the entries of an older layout.
 */
export function prune(cacheDir, { keep = KEEP, first = () => false, now = Date.now(), incoming = null } = {}) {
  return cacheOp("pruning the cache", () => pruneNow(cacheDir, { keep, first, now, incoming }));
}
function pruneNow(cacheDir, { keep, first, now, incoming }) {
  const removed = [];
  removed.admit = true;
  if (!existsSync(cacheDir)) return removed;
  const kinds = { next: [], client: [] };
  const drop = (name) => (rmSync(join(cacheDir, name), { recursive: true, force: true }), removed.push(name));
  for (const name of readdirSync(cacheDir)) {
    if (name === ".lock") continue;
    const p = join(cacheDir, name);
    if (name.startsWith(".tmp-")) {
      if (now - statSync(p).mtimeMs > 86_400_000) drop(name);
      continue;
    }
    const kind = name.startsWith("next-") ? "next" : name.startsWith("client-") ? "client" : null;
    if (kind === null || !existsSync(join(p, "stamp.json"))) drop(name);
    else kinds[kind].push({ name, used: statSync(join(p, "stamp.json")).mtimeMs, first: first(name, readStamp(p)) });
  }
  // An entry about to be stored is ranked with its own kind (as the newest), so making room for it
  // never evicts what outranks it, nor an entry of the other kind; when it does not make the cut
  // itself, `admit` is false and nothing goes for it.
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
}

const touch = (entry) => {
  const now = new Date();
  utimesSync(join(entry, "stamp.json"), now, now);
};

/**
 * The skew builds under `target`, each part from the cache when it can serve: the servers one step
 * ahead from the most recently used `next` entry of the tree's key that passes `accept(entry, stamp)`
 * (null, or why not: the caller's landed-and-same-exports check), the pinned client from its own
 * `client` entry. A hit is copied, under the lock, to a staging dir of this run's own, so another
 * check that evicts it meanwhile changes nothing here. What no entry serves is built (`buildClient()`,
 * `buildNext()`; they fill `target`) and stored: each build is its own entry (by the commit it was
 * built from), so a build of a batch that does not land never takes the place of a landed one; an
 * entry of the same name that does not serve is replaced by the fresh build. An entry whose files no
 * longer match its stamp is removed; one the caller refuses stays until prune drops it, the current
 * key's landed builds kept first (`landed(stamp)`); prune runs on every lookup and before a store,
 * so a run that dies after storing leaves at most one entry over KEEP. Then `cleanup()` (the builds'
 * leftovers, also after a failed build) and the parts put under `target`. A fault of the cache's
 * disk or lock throws CacheFault (the machine's); a failed build throws what it threw.
 * Returns {hit, clientHit, key, entry, clientEntry}.
 */
export function restoreOrBuild({ root, cacheDir, target, commit, buildNext, buildClient, cleanup = () => {}, accept = () => null, landed = () => true, builtFrom = null, log = console.log, keys = {} }) {
  const key = keys.next ?? skewKey(root);
  const ckey = commit ? (keys.client ?? clientKey(root)) : null;
  const first = (name, stamp) => name.startsWith(`next-${key}-`) && stamp?.key === key && landed(stamp);
  const stage = cacheOp("making a staging dir", () => (mkdirSync(target, { recursive: true }), mkdtempSync(join(target, ".skew-stage-"))));
  const serves = (entry, list, k) => problem(entry, k, list) === null;
  try {
    const found = withLock(cacheDir, () => {
      prune(cacheDir, { first });
      let next = null;
      const tried = [];
      const names = readdirSync(cacheDir).filter((n) => n.startsWith(`next-${key}-`));
      const used = (n) => (existsSync(join(cacheDir, n, "stamp.json")) ? statSync(join(cacheDir, n, "stamp.json")).mtimeMs : 0);
      for (const n of names.sort((a, b) => used(b) - used(a))) {
        const entry = join(cacheDir, n);
        const bad = problem(entry, key, nextParts());
        if (bad !== null) {
          rmSync(entry, { recursive: true, force: true });
          tried.push(`${n.slice(-12)}: ${bad}, removed`);
          continue;
        }
        const why = accept(entry, readStamp(entry));
        if (why === null) {
          next = entry;
          break;
        }
        tried.push(`${n.slice(-12)}: ${why}`);
      }
      for (const t of tried) log(`land-skew-cache: ${key.slice(0, 12)} entry not used (${t})`);
      let client = null;
      if (ckey) {
        const entry = join(cacheDir, entryName("client", ckey));
        if (existsSync(entry)) {
          const bad = problem(entry, ckey, clientParts(commit));
          if (bad === null) client = entry;
          else rmSync(entry, { recursive: true, force: true }), log(`land-skew-cache: the pinned client's entry is removed (${bad})`);
        }
      }
      for (const e of [next, client]) if (e) touch(e);
      if (next) materialize(next, stage, nextParts());
      if (client) materialize(client, stage, clientParts(commit));
      return { next, client };
    });
    const clientOk = !ckey || found.client !== null;
    log(`land-skew-cache: ${found.next ? `hit ${key.slice(0, 12)} (${found.next})` : `miss ${key.slice(0, 12)}: building the servers one step ahead`}; ${ckey ? (found.client ? "pinned client: hit" : "pinned client: miss, building it") : "no pinned client"}`);
    let stored = { next: found.next, client: found.client };
    try {
      if (!clientOk) buildClient();
      if (!found.next) buildNext();
      if (!found.next || !clientOk) {
        stored = withLock(cacheDir, () => {
          // Room first, within the build's own kind and only when it makes the cut itself: a store
          // that dies leaves the cache bounded, and a red batch's build never pushes a landed one out.
          const out = { next: found.next, client: found.client };
          if (!found.next) {
            const name = entryName("next", key, builtFrom);
            if (prune(cacheDir, { first, incoming: { kind: "next", name, first: landed({ builtFrom }) } }).admit) {
              out.next = store(cacheDir, name, target, nextParts(), { kind: "next", key, builtFrom }, { keep: (e) => serves(e, nextParts(), key) && accept(e, readStamp(e)) === null });
              materialize(out.next, stage, nextParts());
            } else materialize(target, stage, nextParts());
          }
          if (!clientOk) {
            const name = entryName("client", ckey);
            if (prune(cacheDir, { first, incoming: { kind: "client", name, first: false } }).admit) {
              out.client = store(cacheDir, name, target, clientParts(commit), { kind: "client", key: ckey, commit }, { keep: (e) => serves(e, clientParts(commit), ckey) });
              materialize(out.client, stage, clientParts(commit));
            } else materialize(target, stage, clientParts(commit));
          }
          return out;
        });
        cleanup();
      }
    } catch (e) {
      try {
        cleanup();
      } catch {}
      throw e;
    }
    materialize(stage, target, nextParts());
    if (ckey) materialize(stage, target, clientParts(commit));
    return { hit: found.next !== null && clientOk, clientHit: ckey ? found.client !== null : null, key, entry: stored.next, clientEntry: stored.client };
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}
