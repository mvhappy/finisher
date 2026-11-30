// The pure parts of build-test.mjs's addon step, which runs the cargo build `napi build` would run
// and copies the library only when it changed. `napi build` itself copies through a hashing
// filesystem transaction that reads the 66 MB addon about 20 times, 6.5-15 s of every vitest run
// even when nothing changed. The names below are @napi-rs/cli 3.10.9's (`getArtifactNames`,
// `createArtifactDestinationName`, `parseTriple`); a host missing from HOSTS keeps `napi build`.
import { randomBytes } from "node:crypto";
import { closeSync, copyFileSync, fstatSync, lstatSync, openSync, readSync, readdirSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";

// Host triple -> napi's `--platform` suffix and the cdylib's file name for crate `fin-node`
// (cargo writes lib `fin_node`). No musl or other host: napi adds env (RUSTFLAGS, a linker) for some.
const HOSTS = {
  "x86_64-unknown-linux-gnu": { suffix: "linux-x64-gnu", lib: "libfin_node.so" },
  "aarch64-unknown-linux-gnu": { suffix: "linux-arm64-gnu", lib: "libfin_node.so" },
  "x86_64-apple-darwin": { suffix: "darwin-x64", lib: "libfin_node.dylib" },
  "aarch64-apple-darwin": { suffix: "darwin-arm64", lib: "libfin_node.dylib" },
  "x86_64-pc-windows-msvc": { suffix: "win32-x64-msvc", lib: "fin_node.dll" },
  "aarch64-pc-windows-msvc": { suffix: "win32-arm64-msvc", lib: "fin_node.dll" },
};

/** `rustc -vV`'s output -> its host triple, or null. */
export function hostTriple(rustcVersion) {
  const line = rustcVersion.split(/\r?\n/).find((l) => l.startsWith("host: "));
  return line ? line.slice(6).trim() || null : null;
}

/** The library cargo builds and the name napi gives it in the output dir, or null (use napi). */
export function addonNames(triple, binaryName = "fin-node") {
  const host = Object.hasOwn(HOSTS, triple) ? HOSTS[triple] : null;
  return host ? { lib: host.lib, out: `${binaryName}.${host.suffix}.node` } : null;
}

/** The args and the env additions napi 3.10.9 runs cargo with, for a host in HOSTS (no typedef: fin-node's napi-derive has no `type-def`). */
export function cargoBuild(triple, manifestPath, features, env) {
  const args = ["build", "--features", features, "--target", triple, "--release", "--manifest-path", manifestPath];
  // napi's setEnvs: RUSTFLAGS from RUSTFLAGS, else CARGO_BUILD_RUSTFLAGS, set only when non-empty.
  const rustflags = env.RUSTFLAGS ?? env.CARGO_BUILD_RUSTFLAGS ?? "";
  return { command: env.CARGO ?? "cargo", args, envs: rustflags.length ? { RUSTFLAGS: rustflags } : {} };
}

/**
 * What the stamp records: the source library's size, mtime, inode (dev+ino) and ctime, and the
 * copied file's size, mtime, inode and ctime. A rebuild with restored times, or a `cargo clean` and
 * a rebuild that lands on the same size and mtime, still changes the ctime (no tool can set it) or
 * the inode (a relink makes a new file); so does an output rewritten in place.
 */
export function stampOf(src, srcStat, destStat) {
  return {
    src,
    size: srcStat.size,
    mtimeMs: srcStat.mtimeMs,
    dev: srcStat.dev,
    ino: srcStat.ino,
    ctimeMs: srcStat.ctimeMs,
    destSize: destStat.size,
    destMtimeMs: destStat.mtimeMs,
    destIno: destStat.ino,
    destCtimeMs: destStat.ctimeMs,
  };
}

/**
 * Whether the library must be copied: always, unless the stamp names this source with its current
 * stat, and the output is still the file the stamped copy left (size, mtime, inode, ctime). No content
 * hash: that is the cost this skips.
 */
export function needsCopy(stamp, src, srcStat, destStat) {
  if (!stamp || typeof stamp !== "object" || !destStat) return true;
  const want = stampOf(src, srcStat, destStat);
  return Object.keys(want).some((k) => stamp[k] !== want[k]);
}

/** A temp name beside `dest`, `.<name>.<pid>-<12 hex>.tmp`: unique per process and call, matched by the `.<name>*.tmp` ignores and by sweepTemps. */
export function tempPath(dest, pid = process.pid, rand = randomBytes(6).toString("hex")) {
  return join(dirname(dest), `.${basename(dest)}.${pid}-${rand}.tmp`);
}

// Older than any copy in progress.
const STALE_MS = 60 * 60 * 1000;

const escape = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Removes temp files an interrupted copy left in `dir`, named by tempPath for one of `names` (output basenames), older than an hour. */
export function sweepTemps(dir, names, now = Date.now()) {
  const temp = new RegExp(`^\\.(?:${names.map(escape).join("|")})\\.\\d+-[0-9a-f]{12}\\.tmp$`);
  const removed = [];
  let entries;
  try {
    entries = readdirSync(dir);
  } catch {
    return removed;
  }
  for (const entry of entries) {
    if (!temp.test(entry)) continue;
    const path = join(dir, entry);
    try {
      if (now - lstatSync(path).mtimeMs < STALE_MS) continue;
      rmSync(path, { force: true });
      removed.push(path);
    } catch {
      // Gone already: another run swept it.
    }
  }
  return removed;
}

// A path is opened (and closed) here; a handle (a number) is the caller's, read from its start.
function withHandle(f, use) {
  if (typeof f === "number") return use(f);
  const fd = openSync(f, "r");
  try {
    return use(fd);
  } finally {
    closeSync(fd);
  }
}

/** Whether two files, each a path or an open handle, hold the same bytes: the sizes, then the contents, read in chunks. */
export function sameFile(a, b) {
  return withHandle(a, (fa) =>
    withHandle(b, (fb) => {
      if (fstatSync(fa).size !== fstatSync(fb).size) return false;
      const ba = Buffer.alloc(1 << 20);
      const bb = Buffer.alloc(1 << 20);
      for (let pos = 0; ; ) {
        const na = readSync(fa, ba, 0, ba.length, pos);
        const nb = readSync(fb, bb, 0, bb.length, pos);
        if (na !== nb || !ba.subarray(0, na).equals(bb.subarray(0, nb))) return false;
        if (na === 0) return true;
        pos += na;
      }
    }),
  );
}

// What renaming over a `.node` a process has loaded fails with on Windows.
const LOCKED = new Set(["EPERM", "EBUSY", "EACCES"]);

/**
 * Copies `src` to `dest` through a temp file and a rename: a running test never sees a half-written
 * addon, and two builds at once never write the same temp file. Returns the output's stat to stamp,
 * taken from one open handle on it (fstat), or null when another run's rename replaced this copy
 * (its inode is not the temp's), so no stamp is written and the next run copies again. On Windows, a
 * rename over an addon a test has loaded fails; the first run after an upgrade has no stamp, so the
 * temp copy's bytes are compared once with that handle's: identical, the file compared is kept and
 * stamped; different, it fails. Another run may replace the output after this returns, so the stamp
 * goes through stampIfCurrent. `io` is for tests.
 */
export function publish(src, dest, io = {}) {
  const { rename = renameSync, same = sameFile, platform = process.platform } = io;
  const tmp = tempPath(dest);
  try {
    copyFileSync(src, tmp);
    const ino = statSync(tmp).ino;
    try {
      rename(tmp, dest);
    } catch (err) {
      if (platform !== "win32" || !LOCKED.has(err?.code)) throw err;
      return withHandle(dest, (fd) => {
        if (!same(tmp, fd)) {
          throw new Error(`build-test: ${dest} is in use by a running test (${err.code}) and differs from the new build: stop it and re-run`);
        }
        return fstatSync(fd);
      });
    }
    const destStat = withHandle(dest, fstatSync);
    return destStat.ino === ino ? destStat : null;
  } finally {
    rmSync(tmp, { force: true });
  }
}

// What names one file: a replacement (a new inode) or a rewrite in place (ctime) changes it.
const IDENTITY = ["ino", "size", "mtimeMs", "ctimeMs"];

/**
 * Writes the stamp only while `dest`'s path still names the file publish returned (`destStat`,
 * from its handle): another run that replaced it since leaves no stamp, so the next run copies
 * again. Returns whether it wrote. `io` is for tests.
 */
export function stampIfCurrent(path, stamp, dest, destStat, io = {}) {
  const { stat = statSync } = io;
  let now;
  try {
    now = stat(dest);
  } catch {
    return false;
  }
  if (IDENTITY.some((k) => now[k] !== destStat[k])) return false;
  writeStamp(path, stamp, io);
  return true;
}

/** Writes the stamp through a temp file and a rename, removing the temp whatever happens. `io` is for tests. */
export function writeStamp(path, stamp, io = {}) {
  const { rename = renameSync } = io;
  const tmp = tempPath(path);
  try {
    writeFileSync(tmp, `${JSON.stringify(stamp)}\n`);
    rename(tmp, path);
  } finally {
    rmSync(tmp, { force: true });
  }
}
