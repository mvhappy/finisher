import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { touchWorktree } from "./target-handoff.mjs";

const git = (cwd, ...args) => assert.equal(spawnSync("git", args, { cwd }).status, 0, `git ${args.join(" ")}`);

test("touches tracked and untracked files, not ignored ones, and skips deleted tracked files", (t) => {
  const root = mkdtempSync(join(tmpdir(), "target-handoff-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, "crates/a/src"), { recursive: true });
  const files = { ".gitignore": "target/\n", "crates/a/src/lib.rs": "pub fn v() {}\n", "gone.rs": "x\n" };
  for (const [p, body] of Object.entries(files)) writeFileSync(join(root, p), body);
  git(root, "init", "-q");
  git(root, "add", "-A");
  rmSync(join(root, "gone.rs"));
  writeFileSync(join(root, "new.rs"), "y\n");
  mkdirSync(join(root, "target"));
  writeFileSync(join(root, "target/out"), "z\n");
  const old = new Date("2020-01-01T00:00:00Z");
  for (const p of [".gitignore", "crates/a/src/lib.rs", "new.rs", "target/out"]) utimesSync(join(root, p), old, old);

  const now = new Date("2030-01-01T00:00:00Z");
  assert.equal(touchWorktree(join(root, "crates/a"), now), 3);
  for (const p of [".gitignore", "crates/a/src/lib.rs", "new.rs"]) assert.equal(statSync(join(root, p)).mtimeMs, now.getTime(), p);
  assert.equal(statSync(join(root, "target/out")).mtimeMs, old.getTime());
});

test("a directory outside git fails", (t) => {
  const root = mkdtempSync(join(tmpdir(), "target-handoff-nogit-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  assert.throws(() => touchWorktree(root), /not in a git work tree/);
});
