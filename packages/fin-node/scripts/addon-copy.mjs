// The pure parts of build-test.mjs's addon step, which runs the cargo build `napi build` would run
// and copies the library only when it changed. `napi build` itself copies through a hashing
// filesystem transaction that reads the 66 MB addon about 20 times, 6.5-15 s of every vitest run
// even when nothing changed. The names below are @napi-rs/cli 3.10.9's (`getArtifactNames`,
// `createArtifactDestinationName`, `parseTriple`); a host missing from HOSTS keeps `napi build`.
import { randomBytes } from "node:crypto";
import { lstatSync, readdirSync, rmSync } from "node:fs";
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

/** What the stamp records: the source library's and the copied file's size and mtime. */
export function stampOf(src, srcStat, destStat) {
  return { src, size: srcStat.size, mtimeMs: srcStat.mtimeMs, destSize: destStat.size, destMtimeMs: destStat.mtimeMs };
}

/**
 * Whether the library must be copied: always, unless the stamp names this source with its current
 * size and mtime, and the output still has the size and mtime the copy left. No content hash: that
 * is the cost this skips.
 */
export function needsCopy(stamp, src, srcStat, destStat) {
  if (!stamp || typeof stamp !== "object" || !destStat) return true;
  const want = stampOf(src, srcStat, destStat);
  return Object.keys(want).some((k) => stamp[k] !== want[k]);
}

/** A temp name beside `dest`, unique per process and call, matched by the `.<name>*.tmp` ignores. */
export function tempPath(dest, pid = process.pid, rand = randomBytes(6).toString("hex")) {
  return join(dirname(dest), `.${basename(dest)}.${pid}-${rand}.tmp`);
}

// Older than any copy in progress.
const STALE_MS = 60 * 60 * 1000;

/** Removes temp files an interrupted copy left in `dir` (from tempPath), older than an hour. */
export function sweepTemps(dir, names, now = Date.now()) {
  const removed = [];
  let entries;
  try {
    entries = readdirSync(dir);
  } catch {
    return removed;
  }
  for (const entry of entries) {
    if (!names.some((n) => entry.startsWith(`.${n}.`) && entry.endsWith(".tmp"))) continue;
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
