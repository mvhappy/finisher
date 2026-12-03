// Writes fin-node's source stamp (#1103, ../source-stamp.js) beside a built binary. A build script
// takes `sourcesNow(repo)` before it builds and `writeSourcesStamp(dir, sources)` after it
// succeeded, so a source edit made during the build leaves the binary stale, not stamped fresh.
//
//   node scripts/sources-stamp.mjs <dir>           stamps <dir> with the checkout's sources now
//   node scripts/sources-stamp.mjs capture <dir>   before a build: the sources now, pending in <dir>
//   node scripts/sources-stamp.mjs commit <dir>    after it succeeded: the pending sources become the stamp
//
// `build` (package.json) captures before napi builds and commits after the workers are copied, so a
// Rust edit made while it builds leaves the binary stale rather than stamped with the edited sources.
//
// Without git (or outside a checkout) no stamp is written: the loader then runs no check either.
import { readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { SOURCES_STAMP, gitIn, headCommit, sourceFingerprint, stampJson } from "../source-stamp.js";
import { tempPath } from "./addon-copy.mjs";

export const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");

/** The checkout's sources now (`{ fp, commit }`), or null without git. */
export function sourcesNow(repo = REPO, git = gitIn(repo)) {
  const fp = sourceFingerprint(git);
  return fp && { fp, commit: headCommit(git) };
}

/** Writes the stamp for `sources` into `dir`, through a temp file and a rename; null `sources` writes none. */
export function writeSourcesStamp(dir, sources) {
  if (!sources) {
    console.error(`sources-stamp: git gave no fingerprint of the Rust sources; ${dir} is not stamped`);
    return null;
  }
  const dest = join(dir, SOURCES_STAMP);
  const tmp = tempPath(dest);
  try {
    writeFileSync(tmp, stampJson(sources.fp, sources.commit));
    renameSync(tmp, dest);
  } finally {
    rmSync(tmp, { force: true });
  }
  return dest;
}

/** Where `capture` keeps the sources of a build in progress, beside the stamp it becomes. */
export const PENDING = `${SOURCES_STAMP}.pending`;

/** `capture`: the sources now, kept in `dir` until `commit`; none (no git) removes any old pending. */
export function capturePending(dir, sources = sourcesNow()) {
  const pending = join(dir, PENDING);
  rmSync(pending, { force: true });
  if (sources) writeFileSync(pending, JSON.stringify(sources));
  return sources;
}

/** `commit`: the captured sources become `dir`'s stamp; without a capture nothing is stamped. */
export function commitPending(dir) {
  const pending = join(dir, PENDING);
  let sources = null;
  try {
    sources = JSON.parse(readFileSync(pending, "utf8"));
  } catch {
    // No capture (or no git at capture time): leave the binary unstamped.
  }
  const written = writeSourcesStamp(dir, sources);
  rmSync(pending, { force: true });
  return written;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [verb, dirArg] = process.argv[2] === "capture" || process.argv[2] === "commit" ? [process.argv[2], process.argv[3]] : ["now", process.argv[2]];
  if (!dirArg) {
    console.error("usage: node scripts/sources-stamp.mjs [capture|commit] <dir>");
    process.exit(2);
  }
  const dir = resolve(dirArg);
  if (verb === "capture") capturePending(dir);
  else if (verb === "commit") commitPending(dir);
  else writeSourcesStamp(dir, sourcesNow());
}
