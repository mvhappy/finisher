// Incremental gates (test-speed Task 15, #1050): a step that passed on exactly the inputs it
// reads now is skipped. A step's key is a sha256 over the step itself, the machine (platform,
// arch, Node), the environment that steers the gates (FIN_*, RUST*, CARGO_* but the target dir,
// NODE_OPTIONS), the content of the working tree it reads (tracked files as they are on disk,
// untracked ones not ignored, marked untracked since some checks read only tracked files,
// submodules by their checked-out commit), the installed packages (node_modules/.pnpm/lock.yaml,
// what pnpm last installed) and, unless the step is declared not to read git history, the commits
// of the range check-commit-messages.mjs reads. Other ignored files are not keyed: a step that
// reads them (build outputs, as `pnpm pack` lists what is on disk) is marked `cache: false`.
// A green run leaves an empty file named by its key in the cache directory, outside the checkout
// (FIN_GATES_CACHE_DIR, else $XDG_CACHE_HOME/finisher/gates, else ~/.cache/finisher/gates); keys
// are content addresses, so worktrees share them. A step is marked green only when the tree it
// reads is the same after the run as before it.
//
// Never in CI or the land check (`CI` set; land-check.sh exports CI=true), with `--fast` or
// `--scope`, or with FIN_GATES_CACHE=0. A tree the snapshot cannot read exactly (a merge
// conflict, a submodule with changes of its own, an untracked directory such as a nested
// repository) runs every step. A file edited and put back while the gates run is not seen. cargo deny is never cached:
// its advisories come from the network.
//
// What a step reads (`inputs` in its options): every file unless it names a narrower set below.
// The sets are by what a tool can read at all, not by directory, so moving a file never hides it.
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, readlinkSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { range } from "./check-commit-messages.mjs";

/** tsc reads TypeScript, JavaScript, JSON and its configs, never Rust or Markdown. */
const NOT_RUST = (p) => !/\.(rs|md)$/.test(p);
/** `cargo fmt` reads Rust sources and the manifests and configs (TOML), cargo metadata the lockfile; the check is a script. */
const RUST_FMT = (p) => /\.(rs|toml)$/.test(p) || p === "Cargo.lock" || p.startsWith("scripts/");
export const INPUTS = { "not-rust": NOT_RUST, "rust-fmt": RUST_FMT };

/** Why the cache is off for this run, or null when it is on. */
export function cacheOff(env, { fast = false, scope = "full" } = {}) {
  if (env.CI !== undefined && env.CI !== "" && env.CI !== "false") return "CI";
  if (env.LAND_HEAD) return "the land check";
  if (env.FIN_GATES_CACHE === "0") return "FIN_GATES_CACHE=0";
  if (fast) return "--fast";
  if (scope !== "full") return "--scope";
  return null;
}

export function cacheDir(env = process.env) {
  if (env.FIN_GATES_CACHE_DIR) return env.FIN_GATES_CACHE_DIR;
  return join(env.XDG_CACHE_HOME || join(homedir(), ".cache"), "finisher", "gates");
}

function git(root, args, input) {
  const r = spawnSync("git", args, { cwd: root, input, encoding: "utf8", maxBuffer: 1 << 30 });
  if (r.status !== 0) throw new Error(`git ${args.join(" ")}: ${(r.stderr ?? "").trim()}`);
  return r.stdout;
}

/** `git status --porcelain=v2 -z` records: the paths whose disk content may differ from the index. */
export function parseStatus(out) {
  const recs = out.split("\0");
  const changed = [];
  for (let i = 0; i < recs.length; i++) {
    const r = recs[i];
    if (!r) continue;
    if (r.startsWith("u ")) return { exact: false, why: "a merge conflict" };
    if (r.startsWith("? ")) changed.push({ path: r.slice(2), untracked: true });
    else if (r.startsWith("1 ") || r.startsWith("2 ")) {
      const f = r.split(" ");
      const sub = f[2];
      const path = f.slice(r.startsWith("1 ") ? 8 : 9).join(" ");
      if (sub.startsWith("S") && (sub[2] === "M" || sub[3] === "U")) return { exact: false, why: `submodule ${path} has changes of its own` };
      changed.push({ path, submodule: sub.startsWith("S") });
      if (r.startsWith("2 ")) changed.push({ path: recs[++i] }); // a rename's source path
    }
  }
  return { exact: true, changed };
}

/**
 * The working tree as `path -> content id`: the index's entries, with every path git status
 * reports read from disk (a deleted one dropped). `{ exact: false, why }` when it cannot be read exactly.
 */
export function snapshot(root) {
  const files = new Map();
  for (const rec of git(root, ["ls-files", "-s", "-z"]).split("\0")) {
    if (!rec) continue;
    const tab = rec.indexOf("\t");
    const [mode, id] = rec.slice(0, tab).split(" ");
    files.set(rec.slice(tab + 1), `${mode} ${id}`);
  }
  const st = parseStatus(git(root, ["status", "--porcelain=v2", "-z", "--untracked-files=all", "--ignore-submodules=none"]));
  if (!st.exact) return st;
  const toHash = [];
  for (const { path, submodule, untracked } of st.changed) {
    const abs = join(root, path);
    if (submodule) {
      files.set(path, `160000 ${git(abs, ["rev-parse", "HEAD"]).trim()}`);
      continue;
    }
    let s;
    try {
      s = lstatSync(abs);
    } catch {
      files.delete(path);
      continue;
    }
    const mark = untracked ? "?" : "";
    if (s.isSymbolicLink()) files.set(path, `${mark}120000 link:${readlinkSync(abs)}`);
    else if (s.isFile()) toHash.push([path, `${mark}${s.mode & 0o111 ? "100755" : "100644"}`]);
    else if (untracked) return { exact: false, why: `${path} is an untracked directory (a nested repository?)` };
    else files.delete(path);
  }
  if (toHash.length) {
    const ids = git(root, ["hash-object", "--stdin-paths"], toHash.map(([p]) => p).join("\n") + "\n").trim().split("\n");
    toHash.forEach(([p, mode], i) => files.set(p, `${mode} ${ids[i]}`));
  }
  return { exact: true, files };
}

/** One sha256 over the files `inputs` admits, in path order. */
export function treeDigest(files, inputs = () => true) {
  const h = createHash("sha256");
  for (const p of [...files.keys()].sort()) if (inputs(p)) h.update(`${p}\0${files.get(p)}\0`);
  return h.digest("hex");
}

/** The environment that steers a step: platform, Node and the variables the gates and tools read. */
export function envStamp(env = process.env, platform = process.platform, arch = process.arch, node = process.version) {
  const vars = Object.keys(env)
    .filter((k) => /^(FIN_|RUST|CARGO_)/.test(k) || k === "NODE_OPTIONS")
    .filter((k) => k !== "CARGO_TARGET_DIR" && k !== "FIN_GATES_CACHE_DIR" && k !== "FIN_GATES_JOBS")
    .sort()
    .map((k) => `${k}=${env[k]}`);
  return JSON.stringify([platform, arch, node, vars]);
}

/** The range's commits as ids, for the steps that read history; a range that does not resolve keys as itself. */
export function historyStamp(root, env = process.env) {
  const r = range(root, env);
  if (r.error) return `error:${r.error}`;
  const rev = (x) => git(root, ["rev-parse", `${x}^{commit}`]).trim();
  return `${rev(r.base)}..${rev(r.head)}`;
}

/** What pnpm last installed here: its copy of the lockfile, or a mark that there is none. */
export function installStamp(root) {
  try {
    return createHash("sha256").update(readFileSync(join(root, "node_modules", ".pnpm", "lock.yaml"))).digest("hex");
  } catch {
    return "none";
  }
}

export function stepKey([cmd, args, o], { files, env, history, install = "" }) {
  const inputs = o?.inputs ? INPUTS[o.inputs] : undefined;
  if (o?.inputs && !inputs) throw new Error(`gates: unknown inputs ${JSON.stringify(o.inputs)}`);
  const h = createHash("sha256");
  h.update(JSON.stringify([cmd, args, o?.inputs ?? "all", env, install, o?.inputs ? "" : history, treeDigest(files, inputs)]));
  return h.digest("hex");
}

/**
 * The cache for one run: `plan(steps)` splits the steps into those to run (with their keys) and
 * those green at this state; `finish(passed)` marks the passed ones green whose inputs are the
 * same on disk now as when the run began (one snapshot after the run, not one per step).
 */
export function openCache({ root, env = process.env, dir = cacheDir(env), now = Date.now(), keepDays = 14 }) {
  const snap = snapshot(root);
  if (!snap.exact) return { off: snap.why };
  const stamp = { files: snap.files, env: envStamp(env), history: historyStamp(root, env), install: installStamp(root) };
  mkdirSync(dir, { recursive: true });
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    try {
      if (now - statSync(p).mtimeMs > keepDays * 86400e3) rmSync(p, { force: true });
    } catch {} // another run pruned it first
  }
  return {
    plan(steps) {
      const run = [];
      const green = [];
      for (const step of steps) {
        if (step[2]?.cache === false) {
          run.push({ step, key: null });
          continue;
        }
        const key = stepKey(step, stamp);
        (existsSync(join(dir, key)) ? green : run).push({ step, key });
      }
      return { run, green };
    },
    finish(passed) {
      if (!passed.length) return 0;
      const after = snapshot(root);
      if (!after.exact) return 0;
      const later = { ...stamp, files: after.files, history: historyStamp(root, env), install: installStamp(root) };
      let n = 0;
      for (const { step, key } of passed) {
        if (key === null || stepKey(step, later) !== key) continue;
        writeFileSync(join(dir, key), "");
        n++;
      }
      return n;
    },
  };
}

/** A step as one short name, for the line that lists the green ones. */
export const stepName = ([cmd, args]) => (cmd === "node" ? args[0].replace(/^scripts\//, "") : `${cmd} ${args.filter((a) => a !== "-q").join(" ")}`);

/**
 * The gates' use of the cache: `run` is the steps to run, `note` the summary's skip (null when
 * none was skipped), `passed(step)` records a step that passed, `finish()` marks them green.
 */
export function useCache(steps, opts, { root = process.cwd(), env = process.env, log = console.log } = {}) {
  const none = { run: steps, note: null, passed() {}, finish() {} };
  const off = cacheOff(env, opts);
  if (off) return none;
  let cache;
  try {
    cache = openCache({ root, env });
  } catch (e) {
    log(`gates: the step cache is off for this run (${e.message})`);
    return none;
  }
  if (cache.off) {
    log(`gates: the step cache is off for this run (${cache.off})`);
    return none;
  }
  const { run, green } = cache.plan(steps);
  const keys = new Map(run.map(({ step, key }) => [step, key]));
  const passed = [];
  if (green.length) log(`gates: green at this state, not run: ${green.map(({ step }) => stepName(step)).join(", ")}`);
  return {
    run: run.map(({ step }) => step),
    note: green.length ? `${green.length} steps green at this state (FIN_GATES_CACHE=0 runs them)` : null,
    passed(step) {
      if (keys.has(step)) passed.push({ step, key: keys.get(step) });
    },
    finish() {
      cache.finish(passed);
    },
  };
}
