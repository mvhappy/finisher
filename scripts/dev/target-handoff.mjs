#!/usr/bin/env node
// Run in a worktree before its first build on a CARGO_TARGET_DIR that another worktree used last
// (AGENTS.md disk hygiene). Cargo names a path crate's build without its worktree's path and judges
// it fresh by file times, so a worktree whose files are older than the dir's last build silently
// reuses the other branch's crates. Setting every tracked and untracked (not ignored) file's time
// to now makes cargo rebuild the workspace's own crates; dependencies stay built.
//
//   node scripts/dev/target-handoff.mjs [--root <dir>]
import { spawnSync } from "node:child_process";
import { lstatSync, utimesSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

/** Touches the files git lists in `root`'s work tree; returns how many were touched. */
export function touchWorktree(root, now = new Date()) {
  const top = spawnSync("git", ["rev-parse", "--show-toplevel"], { cwd: root, encoding: "utf8" });
  if (top.error || top.status !== 0) throw new Error(`target-handoff: ${root} is not in a git work tree`);
  const dir = top.stdout.trim();
  const ls = spawnSync("git", ["ls-files", "-z", "-co", "--exclude-standard"], { cwd: dir, encoding: "utf8", maxBuffer: 1 << 28 });
  if (ls.error || ls.status !== 0) throw new Error(`target-handoff: git ls-files failed: ${ls.stderr}`);
  let touched = 0;
  for (const rel of ls.stdout.split("\0")) {
    if (!rel) continue;
    const path = join(dir, rel);
    let st;
    try {
      st = lstatSync(path);
    } catch {
      continue; // a tracked file deleted in this work tree
    }
    if (!st.isFile()) continue; // a link's target is touched through its own entry, if git lists it
    utimesSync(path, now, now);
    touched++;
  }
  return touched;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const i = process.argv.indexOf("--root");
  const root = i === -1 ? process.cwd() : process.argv[i + 1];
  const n = touchWorktree(root);
  console.log(`target-handoff: touched ${n} files; the next cargo build rebuilds this worktree's crates`);
}
