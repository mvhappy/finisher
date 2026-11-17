// The commit-message gate (readiness audit XCUT-12, owner decision D7): every commit subject
// in range follows Conventional Commits (AGENTS.md), with `merge:` allowed as a type, and none is
// a `wip` commit in any spelling (COMMIT_WIP), which must be reworded or squashed before it
// merges. git's own default merge subjects pass too (`Merge branch '…'`, `Merge remote-tracking
// branch '…'`, `Merge commit '…'`, with git's ` of <url>` and ` into <branch>`; coordinator
// decision 2026-11-17: D7 asked for the `wip` gate, and in-flight branches carry them).
//
// The range is the commits not yet landed, so history already on the integration branch (its
// eleven `wip(...)` commits among it) never fails a run: `<base>..<head>`, merges and the
// commits they bring in included. `head` is FIN_GATE_HEAD, else HEAD. `base` is FIN_GATE_BASE
// when set (empty or forty zeros, as a new branch's push reports, count as unset), else the
// first of DEFAULT_BASES that exists: the integration branch as the gitea remote (`home`) or a
// GitHub clone (`origin`) names it, then `origin/main`. CI sets FIN_GATE_BASE to the push's
// `before` or the PR's base, and FIN_GATE_HEAD to the PR's head (its checkout's HEAD is
// GitHub's synthetic merge). A base that does not resolve, no base at all, or a directory
// outside git fails loudly (COMMIT_BASE_UNAVAILABLE) instead of passing; CI checks out with
// `fetch-depth: 0`.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { report, rootArg } from "./walk.mjs";

export const DEFAULT_BASES = ["home/sp4c-edit-breadth", "origin/sp4c-edit-breadth", "origin/main"];

const TYPES = ["feat", "fix", "docs", "style", "refactor", "perf", "test", "build", "ci", "chore", "revert", "merge"];
const CONVENTIONAL = new RegExp(`^(${TYPES.join("|")})(\\([^()\\s][^()]*\\))?!?: \\S`);
const WIP = /^wip\b/i;
const GIT_MERGE = /^Merge (branch|remote-tracking branch|commit) '[^']+'( of \S+)?( into \S+)?$/;

/** The finding for one subject, or null when it is a Conventional Commits subject. */
export function subjectFinding(subject) {
  if (WIP.test(subject)) return { code: "COMMIT_WIP", hint: "reword or squash it before it merges" };
  if (CONVENTIONAL.test(subject) || GIT_MERGE.test(subject)) return null;
  return { code: "COMMIT_NOT_CONVENTIONAL", hint: `not \`<type>(<scope>)!: <summary>\` with a type of ${TYPES.join(", ")}, nor git's own merge subject` };
}

function git(root, args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 28 });
  return { ok: r.status === 0, out: r.stdout ?? "", err: (r.stderr ?? "").trim() };
}

const isCommit = (root, rev) => git(root, ["rev-parse", "--verify", "--quiet", `${rev}^{commit}`]).ok;
const unset = (v) => v === undefined || v === "" || /^0{40}$/.test(v);

/** `{ base, head }`, or `{ error }`. */
export function range(root, env = process.env) {
  if (!git(root, ["rev-parse", "--git-dir"]).ok) return { error: `${root} is not a git checkout` };
  const head = unset(env.FIN_GATE_HEAD) ? "HEAD" : env.FIN_GATE_HEAD;
  if (!isCommit(root, head)) return { error: `FIN_GATE_HEAD=${head} does not name a commit` };
  if (!unset(env.FIN_GATE_BASE)) {
    return isCommit(root, env.FIN_GATE_BASE)
      ? { base: env.FIN_GATE_BASE, head }
      : { error: `FIN_GATE_BASE=${env.FIN_GATE_BASE} does not name a commit (a shallow clone? fetch the whole history)` };
  }
  const base = DEFAULT_BASES.find((b) => isCommit(root, `refs/remotes/${b}`));
  if (base) return { base, head };
  return { error: `none of ${DEFAULT_BASES.join(", ")} exists: fetch the integration branch, or set FIN_GATE_BASE to the commit the range starts after` };
}

/** The findings for `base..head` and how many commits it holds. */
export function check(root, env = process.env) {
  const r = range(root, env);
  if (r.error) return { violations: [`COMMIT_BASE_UNAVAILABLE: ${r.error}`], count: 0 };
  const log = git(root, ["log", "-z", "--format=%H%x1f%s", `${r.base}..${r.head}`]);
  if (!log.ok) return { violations: [`COMMIT_BASE_UNAVAILABLE: git log ${r.base}..${r.head} failed: ${log.err}`], count: 0 };
  const commits = log.out.split("\0").filter(Boolean).map((e) => e.split("\x1f"));
  const violations = [];
  for (const [sha, subject] of commits) {
    const f = subjectFinding(subject);
    if (f) violations.push(`${f.code}: ${sha.slice(0, 12)} ${subject}: ${f.hint}`);
  }
  return { violations, count: commits.length, label: `${r.base}..${r.head}` };
}

function main() {
  const { violations, count, label } = check(rootArg());
  if (label) console.log(`commit messages: ${count} commit(s) in ${label}`);
  report(violations);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
