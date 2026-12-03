// The source stamp (#1103): every fin-node build writes, beside its `.node` file, a fingerprint of
// the Rust sources it was built from; in a dev checkout the loader refuses a binary whose stamp is
// missing or differs from the checkout's sources, so a stale binary never runs unseen. A published
// package or an installed app has no `crates/` beside it: no check and no git call there.
//
// The fingerprint hashes the git object ids of the Rust inputs at HEAD (`git ls-tree`), their
// uncommitted changes (`git diff HEAD`, submodule commits included) and the untracked, not ignored
// files under them (path and blob id): four git calls at most. Pure apart from the injected git
// runner and file reads, so the tests drive it without a repository.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { join } from "node:path";

/** The stamp's file name, in the directory of the `.node` file it describes. */
export const SOURCES_STAMP = ".fin-node.sources.json";

/** The top-level entries a fin-node build reads. */
export const RUST_INPUTS = ["crates", "third_party", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo"];

// Variables that would point git at another repository, index or work tree than `repo`'s.
const GIT_LOCATION_VARS = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_COMMON_DIR", "GIT_PREFIX"];

/** A git runner for `repo`: `(args, input?) => stdout` (latin1, so bytes survive), or null when git fails. */
export function gitIn(repo, spawn = spawnSync, env = process.env) {
  const gitEnv = { ...env };
  for (const name of GIT_LOCATION_VARS) delete gitEnv[name];
  return (args, input) => {
    const r = spawn("git", args, {
      cwd: repo,
      env: gitEnv,
      input: input === undefined ? undefined : Buffer.from(input, "latin1"),
      encoding: "latin1",
      maxBuffer: 512 * 1024 * 1024,
      stdio: ["pipe", "pipe", "ignore"],
      windowsHide: true,
    });
    return r.error || r.status !== 0 ? null : r.stdout;
  };
}

/**
 * The checkout's Rust-source fingerprint through `git` (a `gitIn` runner): `{ fingerprint, dirty }`,
 * or null when git fails or HEAD has no `crates` (not this repository).
 */
export function sourceFingerprint(git) {
  const tree = git(["ls-tree", "HEAD", "--", ...RUST_INPUTS]);
  if (tree === null || !/\tcrates$/m.test(tree)) return null;
  const diff = git(["diff", "HEAD", "--binary", "--no-ext-diff", "--no-textconv", "--no-color", "--ignore-submodules=untracked", "--", ...RUST_INPUTS]);
  if (diff === null) return null;
  const listed = git(["ls-files", "-z", "--others", "--exclude-standard", "--", ...RUST_INPUTS]);
  if (listed === null) return null;
  // A nested repository is listed as `dir/`: its content is not this checkout's.
  const paths = listed
    .split("\0")
    .filter((p) => p && !p.endsWith("/"))
    .sort();
  let untracked = "";
  if (paths.length) {
    // `--stdin-paths` reads one path per line: a name holding a newline is hashed by itself.
    const batch = paths.filter((p) => !p.includes("\n"));
    const ids = batch.length ? git(["hash-object", "--stdin-paths"], `${batch.join("\n")}\n`) : "";
    if (ids === null) return null;
    const blobs = new Map(ids.trim().split("\n").map((id, i) => [batch[i], id]));
    for (const p of paths.filter((q) => q.includes("\n"))) {
      const id = git(["hash-object", "--", p]);
      if (id === null) return null;
      blobs.set(p, id.trim());
    }
    untracked = paths.map((p) => `${blobs.get(p)} ${p}`).join("\0");
  }
  const fingerprint = createHash("sha256")
    .update("fin-node sources 2\0", "latin1")
    .update(tree, "latin1")
    .update("\0", "latin1")
    .update(diff, "latin1")
    .update("\0", "latin1")
    .update(untracked, "latin1")
    .digest("hex");
  return { fingerprint, dirty: diff !== "" || paths.length > 0 };
}

/** The stamp's JSON for the sources `fp` (a `sourceFingerprint` result) at commit `commit`. */
export function stampJson(fp, commit, builtAt = new Date().toISOString()) {
  return `${JSON.stringify({ fingerprint: fp.fingerprint, commit, dirty: fp.dirty, builtAt }, null, 2)}\n`;
}

/** `HEAD`'s commit id through `git`, or null. */
export function headCommit(git) {
  return git(["rev-parse", "HEAD"])?.trim() || null;
}

const short = (s) => (typeof s === "string" ? s.slice(0, 12) : "?");

function describe(fingerprint, commit, dirty) {
  return `${short(fingerprint)} (${commit ? `commit ${short(commit)}` : "commit unknown"}${dirty ? " + uncommitted changes" : ""})`;
}

/**
 * Refuses a binary in `dir` (ending in a separator) not built from the Rust sources of the checkout
 * at `repo`: throws when its stamp is missing or differs. Skips (returns why) when `env` sets
 * FIN_NODE_ALLOW_STALE=1, when `repo` has no `crates/` (an installed package: git is never run)
 * and when git cannot answer. `git` is a `gitIn` runner, made only when needed.
 */
export function checkNativeSources({ dir, repo, env = process.env, exists, readFile, git = () => gitIn(repo) }) {
  if (env.FIN_NODE_ALLOW_STALE === "1") return "allowed";
  if (!exists(join(repo, "crates"))) return "no checkout";
  const run = git();
  const now = sourceFingerprint(run);
  if (!now) return "no git";
  const stampPath = dir + SOURCES_STAMP;
  let stamp = null;
  try {
    stamp = JSON.parse(readFile(stampPath));
  } catch {
    // Missing or unreadable: refused below like a stale one.
  }
  if (stamp && stamp.fingerprint === now.fingerprint) return "fresh";
  const what = stamp
    ? `was built from other Rust sources than this checkout's: stamp ${describe(stamp.fingerprint, stamp.commit, stamp.dirty)}, sources now ${describe(now.fingerprint, headCommit(run), now.dirty)}`
    : `has no source stamp (${stampPath}): it predates the stamp or was not built by fin-node's build scripts`;
  return refuse(dir, what);
}

function refuse(dir, what) {
  throw new Error(
    `@finisher/fin-node: the native binary in ${dir} ${what}. Rebuild it: \`pnpm --filter @finisher/fin-node build\` ` +
      "(packages/fin-node) or `pnpm --filter @finisher/fin-node build:test` (packages/fin-node/test/native), or the script " +
      "that made this directory; or point FIN_NODE_BINARY_DIR at a fresh build; or set FIN_NODE_ALLOW_STALE=1 to load it anyway.",
  );
}
