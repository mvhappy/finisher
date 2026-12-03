// Writes fin-node's source stamp (#1103, ../source-stamp.js) beside a built binary. A build script
// takes `sourcesNow(repo)` before it builds and `writeSourcesStamp(dir, sources)` after it
// succeeded, so a source edit made during the build leaves the binary stale, not stamped fresh.
//
//   node scripts/sources-stamp.mjs <dir>   stamps <dir> with the checkout's sources now
//
// Without git (or outside a checkout) no stamp is written: the loader then runs no check either.
import { renameSync, rmSync, writeFileSync } from "node:fs";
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

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const dir = process.argv[2];
  if (!dir) {
    console.error("usage: node scripts/sources-stamp.mjs <dir>");
    process.exit(2);
  }
  writeSourcesStamp(resolve(dir), sourcesNow());
}
