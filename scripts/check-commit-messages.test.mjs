import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { fixtureRoot } from "./gate-helpers.mjs";
import { DEFAULT_BASES, subjectFinding } from "./check-commit-messages.mjs";
import { steps } from "./gates.mjs";

const GATE = fileURLToPath(new URL("./check-commit-messages.mjs", import.meta.url));

/** The gate on `root` with only `env` for its FIN_GATE_* variables (CI sets them job-wide). */
function gate(root, env = {}) {
  const base = { ...process.env };
  delete base.FIN_GATE_BASE;
  delete base.FIN_GATE_HEAD;
  const r = spawnSync(process.execPath, [GATE, "--root", root], { encoding: "utf8", env: { ...base, ...env } });
  return { code: r.status, out: r.stdout + r.stderr };
}

function git(root, ...args) {
  const r = spawnSync(
    "git",
    ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...args],
    { cwd: root, encoding: "utf8" },
  );
  assert.equal(r.status, 0, r.stderr);
  return r.stdout.trim();
}

let n = 0;
function commit(root, subject) {
  writeFileSync(join(root, `f${n++}.txt`), "x\n");
  git(root, "add", ".");
  git(root, "commit", "-q", "-m", subject);
  return git(root, "rev-parse", "HEAD");
}

/** A repository whose landed history (on `ref`, a remote-tracking ref) holds a wip commit. */
function repo(ref = "refs/remotes/home/sp4c-edit-breadth") {
  const root = fixtureRoot({ "README.md": "x\n" });
  git(root, "init", "-q", "-b", "work");
  git(root, "add", ".");
  git(root, "commit", "-q", "-m", "chore: init");
  commit(root, "wip(media): landed long ago");
  const landed = commit(root, "feat: landed");
  if (ref) git(root, "update-ref", ref, landed);
  return { root, landed };
}

test("subjects: Conventional Commits types, `merge:` too, pass", () => {
  for (const s of [
    "feat: a",
    "fix(store): b",
    "feat(api)!: c",
    "docs(tasks): Batch R rows fixed",
    "merge: integration into audit-r",
    "merge(sp6e): t16 into export",
    "revert: feat: a",
    "build(deps): bump",
    "ci: pin",
    "chore: x",
    "perf: y",
    "refactor: z",
    "style: w",
    "test: v",
  ])
    assert.equal(subjectFinding(s), null, s);
});

test("subjects: git's own default merge subjects pass, each form", () => {
  for (const s of [
    "Merge branch 'side'",
    "Merge branch 'sp6d-t18' into sp6d-t19",
    "Merge branch 'sp6f' of https://git.home.olhapi.com/olhapi/finisher into sp6f",
    "Merge remote-tracking branch 'home/sp4c-edit-breadth' into sp6e-t16",
    "Merge remote-tracking branch 'refs/remotes/home/sp6e-export' into sp6e-contain",
    "Merge remote-tracking branch 'origin/main'",
    "Merge commit '23aad268' into sp6d-t28",
    "Merge commit '23aad268'",
  ])
    assert.equal(subjectFinding(s), null, s);
});

test("subjects: wip in any spelling is COMMIT_WIP", () => {
  for (const s of ["wip(media): matte encode", "wip: x", "WIP: x", "WIP x", "wip", "Wip(compositor)!: y"])
    assert.equal(subjectFinding(s)?.code, "COMMIT_WIP", s);
});

test("subjects: anything else is COMMIT_NOT_CONVENTIONAL", () => {
  for (const s of [
    "Merge stuff",
    "Merge branch side",
    "Merge home/sp6d-t15 (23aad268) into sp6d-t16",
    "Merge pull request #1 from someone/branch",
    "merge branch 'x'",
    'Revert "feat: a"',
    "fixup! feat: a",
    "squash! feat: a",
    "Feat: capitalised",
    "feature: unknown type",
    "feat:no space",
    "feat: ",
    "feat(): empty scope",
    "update stuff",
  ])
    assert.equal(subjectFinding(s)?.code, "COMMIT_NOT_CONVENTIONAL", s);
});

test("landed history is out of range: only commits not on the default base are checked", () => {
  const { root } = repo();
  commit(root, "fix: new work");
  const r = gate(root);
  assert.equal(r.code, 0, r.out);
  assert.match(r.out, /1 commit\(s\) in home\/sp4c-edit-breadth\.\.HEAD/);
});

test("a wip commit not yet on the base fails, merged in through a true merge too", () => {
  const { root } = repo();
  git(root, "checkout", "-q", "-b", "side");
  const wip = commit(root, "wip(compositor): half done");
  git(root, "checkout", "-q", "work");
  commit(root, "fix: other");
  git(root, "merge", "-q", "--no-ff", "-m", "merge: side into work", "side");
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, new RegExp(`COMMIT_WIP: ${wip.slice(0, 12)} wip\\(compositor\\): half done`));
  assert.doesNotMatch(r.out, /landed long ago/);
  assert.doesNotMatch(r.out, /merge: side into work/);
});

test("git's default merge subjects in range pass: a branch, a remote-tracking branch, a commit", () => {
  const { root } = repo();
  const side = (name) => {
    git(root, "checkout", "-q", "-b", name, "work");
    const sha = commit(root, `feat: ${name}`);
    git(root, "checkout", "-q", "work");
    commit(root, `fix: before ${name}`);
    return sha;
  };
  side("a");
  git(root, "merge", "-q", "--no-ff", "--no-edit", "a");
  const b = side("b");
  git(root, "update-ref", "refs/remotes/home/b", b);
  git(root, "merge", "-q", "--no-ff", "--no-edit", "home/b");
  const c = side("c");
  git(root, "merge", "-q", "--no-ff", "--no-edit", c);
  const subjects = git(root, "log", "--merges", "--format=%s").split("\n");
  assert.deepEqual(subjects, [`Merge commit '${c}' into work`, "Merge remote-tracking branch 'home/b' into work", "Merge branch 'a' into work"]);
  const r = gate(root);
  assert.equal(r.code, 0, r.out);
  assert.match(r.out, /9 commit\(s\) in home\/sp4c-edit-breadth\.\.HEAD/);
});

test("a wip commit brought in by a default merge still fails", () => {
  const { root } = repo();
  git(root, "checkout", "-q", "-b", "side");
  const wip = commit(root, "WIP half done");
  git(root, "checkout", "-q", "work");
  commit(root, "fix: other");
  git(root, "merge", "-q", "--no-ff", "--no-edit", "side");
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, new RegExp(`COMMIT_WIP: ${wip.slice(0, 12)} WIP half done`));
  assert.doesNotMatch(r.out, /Merge branch 'side'/);
});

test("the default bases, in order: home/sp4c-edit-breadth, origin/sp4c-edit-breadth, origin/main", () => {
  assert.deepEqual(DEFAULT_BASES, ["home/sp4c-edit-breadth", "origin/sp4c-edit-breadth", "origin/main"]);
  const { root } = repo("refs/remotes/origin/main");
  const wip = commit(root, "wip: on top of main");
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /in origin\/main\.\.HEAD/);
  assert.match(r.out, new RegExp(`COMMIT_WIP: ${wip.slice(0, 12)}`));
  // home/sp4c-edit-breadth wins over origin/main once it exists.
  git(root, "update-ref", "refs/remotes/home/sp4c-edit-breadth", wip);
  assert.equal(gate(root).code, 0);
});

test("FIN_GATE_BASE and FIN_GATE_HEAD choose the range (CI: the push's or the PR's)", () => {
  const { root, landed } = repo();
  const wip = commit(root, "wip: x");
  const good = commit(root, "fix: y");
  assert.equal(gate(root, { FIN_GATE_BASE: landed }).code, 1);
  assert.equal(gate(root, { FIN_GATE_BASE: wip }).code, 0);
  // A PR checkout's HEAD is GitHub's synthetic merge; FIN_GATE_HEAD names the PR's own head.
  git(root, "checkout", "-q", "--detach", landed);
  commit(root, "Merge abc into def");
  const r = gate(root, { FIN_GATE_BASE: wip, FIN_GATE_HEAD: good });
  assert.equal(r.code, 0, r.out);
  assert.match(r.out, /1 commit\(s\) in [0-9a-f]{40}\.\.[0-9a-f]{40}/);
});

test("an empty or all-zero FIN_GATE_BASE (a new branch's push) falls back to the defaults", () => {
  const { root } = repo();
  commit(root, "fix: new");
  for (const FIN_GATE_BASE of ["", "0".repeat(40)]) {
    const r = gate(root, { FIN_GATE_BASE });
    assert.equal(r.code, 0, r.out);
    assert.match(r.out, /in home\/sp4c-edit-breadth\.\.HEAD/);
  }
});

test("an unknown base fails loudly: FIN_GATE_BASE that does not resolve, or no default base", () => {
  const { root } = repo(null);
  const none = gate(root);
  assert.equal(none.code, 1, none.out);
  assert.match(none.out, /COMMIT_BASE_UNAVAILABLE: none of home\/sp4c-edit-breadth, origin\/sp4c-edit-breadth, origin\/main.*FIN_GATE_BASE/);
  const bad = gate(repo().root, { FIN_GATE_BASE: "nope/branch" });
  assert.equal(bad.code, 1, bad.out);
  assert.match(bad.out, /COMMIT_BASE_UNAVAILABLE: FIN_GATE_BASE=nope\/branch does not name a commit/);
});

test("outside git it fails loudly instead of passing", () => {
  const r = gate(fixtureRoot({ "a.txt": "x\n" }));
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /COMMIT_BASE_UNAVAILABLE/);
});

test("gates.mjs runs it", () => {
  assert.ok(steps.some(([cmd, args]) => cmd === "node" && args[0] === "scripts/check-commit-messages.mjs"));
});
