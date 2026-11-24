// Stage 0 of `scripts/regen.mjs` (#230, `--merge --lock`) and the Cargo.lock guard of every run.
//
// The seed is the integration side of the merge: the parent that is or contains the integration
// branch (`check-commit-messages.mjs`'s `range`: FIN_GATE_BASE, else home/ or origin/
// sp4c-edit-breadth, else origin/main), so a lock-only upgrade on integration (an advisory fix)
// survives a merge of integration into a feature branch. When both parents contain it, the one
// that is it, else ours. Neither: REGEN_LOCK_NO_INTEGRATION, nothing runs.
//
// The re-resolved lock is checked after the resolver and after every later row:
//  - lock_adds_no_version: every `(name, version, source)` is in one parent's lock
//    (REGEN_LOCK_NEW_VERSION);
//  - no downgrade, per semver-compatible line (`semverLine`: the major, `0.minor` or `0.0.patch`) of
//    every `(name, source)`: for each line ours or theirs holds, the result's newest version in it
//    is at least the newest each parent holds in it; a line the result drops must be a removal
//    (in the merge base `:1:` and missing from one parent), never a line both parents hold or one
//    parent added (REGEN_LOCK_DOWNGRADE). A newer line therefore never hides a lower result on
//    another, and a version one parent dropped while the other kept it may stay (a removal on one
//    side). A genuine need for an older version is resolved by hand.
// Any failure puts the conflicted lock back, still unmerged, for hand resolution.
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { range } from "../check-commit-messages.mjs";
import { Fail, git, runCommand } from "./common.mjs";

export const LOCK_FILE = "Cargo.lock";

/** Cargo.lock's packages, keyed `name version source`. */
export function lockPackages(text) {
  const keys = new Map();
  for (const block of text.split(/^\[\[package\]\]\s*$/m).slice(1)) {
    const field = (k) => block.match(new RegExp(`^${k} = "([^"]*)"`, "m"))?.[1] ?? "";
    const name = field("name");
    if (!name) continue;
    const p = { name, version: field("version"), source: field("source") };
    keys.set(`${p.name} ${p.version} ${p.source}`, p);
  }
  return keys;
}

/** Semver order (build metadata ignored; a pre-release sorts before its release). */
export function compareVersions(a, b) {
  const parse = (v) => {
    const [core, ...pre] = v.split("+")[0].split("-");
    return { core: core.split(".").map(Number), pre: pre.length ? pre.join("-").split(".") : null };
  };
  const x = parse(a);
  const y = parse(b);
  for (let i = 0; i < Math.max(x.core.length, y.core.length); i++) {
    const d = (x.core[i] ?? 0) - (y.core[i] ?? 0);
    if (d) return Math.sign(d);
  }
  if (!x.pre || !y.pre) return x.pre ? -1 : y.pre ? 1 : 0;
  for (let i = 0; i < Math.max(x.pre.length, y.pre.length); i++) {
    const [p, q] = [x.pre[i], y.pre[i]];
    if (p === undefined || q === undefined) return p === undefined ? -1 : 1;
    if (p === q) continue;
    const [np, nq] = [/^\d+$/.test(p), /^\d+$/.test(q)];
    if (np && nq) return Math.sign(Number(p) - Number(q));
    if (np !== nq) return np ? -1 : 1;
    return p < q ? -1 : 1;
  }
  return 0;
}

const newest = (versions) => [...versions].sort(compareVersions).at(-1);

/** A version's semver-compatible line: the major from 1.0.0, `0.minor` for 0.x, `0.0.patch` for 0.0.x. */
export function semverLine(v) {
  const [major = 0, minor = 0, patch = 0] = v.split("+")[0].split("-")[0].split(".").map(Number);
  return major ? `${major}` : minor ? `0.${minor}` : `0.0.${patch}`;
}

/** `name source` -> line -> the set of versions locked. */
function linesByPackage(pkgs) {
  const m = new Map();
  for (const p of pkgs.values()) {
    const k = `${p.name} ${p.source}`;
    if (!m.has(k)) m.set(k, new Map());
    const lines = m.get(k);
    const line = semverLine(p.version);
    if (!lines.has(line)) lines.set(line, new Set());
    lines.get(line).add(p.version);
  }
  return m;
}

/** The REGEN_LOCK_DOWNGRADE lines for `result` against the merge base and both parents. */
export function downgrades(result, { base, ours, theirs }) {
  const [B, O, T, R] = [base, ours, theirs, result].map(linesByPackage);
  const none = new Map();
  const bad = [];
  for (const k of new Set([...O.keys(), ...T.keys()])) {
    const [b, o, t, r] = [B, O, T, R].map((m) => m.get(k) ?? none);
    const name = k.split(" ")[0];
    for (const line of new Set([...o.keys(), ...t.keys()])) {
      const held = [o.get(line), t.get(line)].filter(Boolean).map(newest);
      const want = newest(held);
      if (r.has(line)) {
        const top = newest(r.get(line));
        if (compareVersions(top, want) < 0) bad.push(`REGEN_LOCK_DOWNGRADE ${name} ${top} (a parent locks ${want})`);
      } else if (held.length === 2 || !b.has(line)) {
        // Gone from the result: only a parent's removal (the line was in the base) may drop it.
        bad.push(`REGEN_LOCK_DOWNGRADE ${name} ${want} (${held.length === 2 ? "both parents lock" : "a parent added"} the ${line} line; the result drops it)`);
      }
    }
  }
  return [...new Set(bad)];
}

const rev = (root, r) => {
  const out = git(root, "rev-parse", "--verify", "--quiet", `${r}^{commit}`);
  return out.ok ? out.out.toString("utf8").trim() : null;
};

/** The stage (2 ours, 3 theirs) of the integration side of the merge in progress. */
export function integrationStage(root) {
  const env = { ...process.env };
  delete env.FIN_GATE_HEAD;
  const r = range(root, env);
  const why = "--lock seeds the re-resolve from the integration side of the merge";
  if (r.error) throw new Fail(`REGEN_LOCK_NO_INTEGRATION: ${r.error}\n${why}`);
  const base = rev(root, r.base);
  const head = rev(root, "HEAD");
  const merge = rev(root, "MERGE_HEAD");
  if (!head || !merge) throw new Fail("REGEN_LOCK_NO_PARENTS: no merge in progress (HEAD and MERGE_HEAD)");
  const contains = (c) => git(root, "merge-base", "--is-ancestor", base, c).ok;
  const [ours, theirs] = [contains(head), contains(merge)];
  if (!ours && !theirs) throw new Fail(`REGEN_LOCK_NO_INTEGRATION: neither parent is or contains ${r.base}\n${why}; resolve Cargo.lock by hand`);
  const stage = ours && theirs ? (merge === base && head !== base ? 3 : 2) : ours ? 2 : 3;
  console.log(`regen: stage 0 lock: integration is ${r.base}; seeding from ${stage === 2 ? "ours (HEAD)" : "theirs (MERGE_HEAD)"}`);
  return stage;
}

function lockStageText(root, n) {
  const r = git(root, "show", `:${n}:${LOCK_FILE}`);
  return r.ok ? r.out : null;
}

/** Stage 0. Returns the resolved state (to check and stage), or null when the lock is not unmerged. */
export async function lockStage(root, lock, unmerged, stage) {
  if (!unmerged.has(LOCK_FILE)) {
    console.log("regen: stage 0 lock: Cargo.lock is not unmerged; nothing to resolve");
    return null;
  }
  const full = join(root, LOCK_FILE);
  const conflicted = readFileSync(full);
  const [b, o, t] = [1, 2, 3].map((n) => lockStageText(root, n));
  if (!o || !t) throw new Fail("REGEN_LOCK_NO_PARENTS: Cargo.lock has no ours/theirs stage to resolve from");
  const pkgs = (buf) => lockPackages(buf ? buf.toString("utf8") : "");
  const state = { conflicted, base: pkgs(b), ours: pkgs(o), theirs: pkgs(t) };
  state.parents = new Set([...state.ours.keys(), ...state.theirs.keys()]);
  writeFileSync(full, stage === 3 ? t : o);
  console.log("regen: stage 0 lock");
  try {
    const r = await runCommand(root, lock.run);
    if (r.status !== 0) throw new Fail(`REGEN_GENERATOR_FAILED lock (exit ${r.status ?? r.signal ?? r.error?.message}); Cargo.lock is left conflicted for hand resolution`);
    checkLock(root, state);
  } catch (e) {
    writeFileSync(full, conflicted);
    throw e;
  }
  return state;
}

/** The parent rules on the lock on disk; a failure puts the conflicted lock back. */
function checkLock(root, state) {
  const full = join(root, LOCK_FILE);
  const result = lockPackages(readFileSync(full, "utf8"));
  const added = [...result].filter(([k]) => !state.parents.has(k)).map(([, p]) => `REGEN_LOCK_NEW_VERSION ${p.name} ${p.version}`);
  const bad = [...added, ...downgrades(result, state)];
  if (!bad.length) return;
  writeFileSync(full, state.conflicted);
  throw new Fail(
    `${bad.join("\n")}\nCargo.lock is left conflicted for hand resolution (the re-resolve chose a version neither parent locks, or undid a parent's upgrade)`,
  );
}

/** Guards Cargo.lock through the generator rows (`check` runs after each). With a resolved lock:
 * `check` re-runs the parent rules and `restore` puts the conflicted lock back. Without: no
 * generator may change it (REGEN_LOCK_CHANGED), and `restore` puts the bytes it started with back. */
export function lockGuard(root, resolved) {
  const full = join(root, LOCK_FILE);
  if (resolved) return { check: () => checkLock(root, resolved), restore: () => writeFileSync(full, resolved.conflicted) };
  const read = () => (existsSync(full) ? readFileSync(full) : null);
  const before = read();
  const same = () => {
    const now = read();
    return now === before || (now && before && now.equals(before));
  };
  const restore = () => {
    if (same()) return;
    if (before) writeFileSync(full, before);
    else rmSync(full, { force: true });
  };
  return {
    check: () => {
      if (same()) return;
      restore();
      throw new Fail("REGEN_LOCK_CHANGED: a generator changed Cargo.lock (cargo ran without --locked); it is put back. Resolve the lock by hand (\`cargo update -p <crate>\` for the crate you changed, then check the diff for downgrades), or for a conflicted lock use --merge --lock");
    },
    restore,
  };
}
