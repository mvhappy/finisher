// Typecheck gate: `tsc --noEmit -p` for every workspace package (the directories
// `pnpm-workspace.yaml` lists that have a package.json), once for its tsconfig.json and once for
// each other `tsconfig.*.json` beside it (e.g. a harness program with its own compiler options,
// #594). Only tracked configs count in a git root, so a local untracked one is not run (#630); a
// root outside git lists the directory. A package without a tsconfig.json, or a workspace that
// lists none, fails the gate; so does any diagnostic (TYPECHECK_FAILED). Uses
// the repository's own TypeScript.
//
// Memory (test-speed Task 4): tsc's default checkers peak at about 4.2 GB on apps/finisherd, and
// runs on a machine short of memory stalled for 10-64 min on about a minute of CPU. Below
// FIN_TYPECHECK_MIN_FREE_GIB of available memory (default 6) each tsc runs `--singleThreaded`
// (about 2.1 GB, 14-21 s instead of 8 s); the diagnostics are the same. A run slower than
// FIN_TYPECHECK_SLOW_S (default 120) prints its time and the free memory before and after, so a
// stall leaves evidence in the gate log. The single-threaded note prints for the first run only.
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { freemem } from "node:os";
import { join } from "node:path";
import { report, rootArg } from "./walk.mjs";

/**
 * The workspace packages, as repository-relative directories, sorted. Reads the `packages:`
 * list of `pnpm-workspace.yaml`: plain directories and `dir/*` globs (the only forms the
 * workspace uses; anything else throws so a new form cannot silently drop a package).
 */
function workspacePackages(root) {
  const lines = readFileSync(join(root, "pnpm-workspace.yaml"), "utf8").split(/\r?\n/);
  const start = lines.findIndex((l) => /^packages:\s*$/.test(l));
  const dirs = new Set();
  for (const line of start === -1 ? [] : lines.slice(start + 1)) {
    if (/^\s*(#|$)/.test(line)) continue; // a comment or blank line, whatever its indent
    if (/^\S/.test(line)) break; // the next top-level key
    const item = line.match(/^\s+-\s+["']?([^"'#]+?)["']?\s*(#.*)?$/);
    if (!item) continue;
    const pattern = item[1];
    if (pattern.startsWith("!")) throw new Error(`pnpm-workspace.yaml: negated pattern ${pattern} is not supported`);
    if (pattern.endsWith("/*") && !pattern.slice(0, -2).match(/[*?[{]/)) {
      const parent = pattern.slice(0, -2);
      if (!existsSync(join(root, parent))) continue;
      for (const e of readdirSync(join(root, parent), { withFileTypes: true })) {
        if (e.isDirectory() && existsSync(join(root, parent, e.name, "package.json"))) dirs.add(`${parent}/${e.name}`);
      }
    } else if (!pattern.match(/[*?[{]/)) {
      if (existsSync(join(root, pattern, "package.json"))) dirs.add(pattern.replace(/\/$/, ""));
    } else {
      throw new Error(`pnpm-workspace.yaml: pattern ${pattern} is not supported (use dir or dir/*)`);
    }
  }
  return [...dirs].sort();
}

/** Whether `root` is the top of a git work tree (not a folder inside another repo's tree). */
function isRepoTop(root) {
  const git = spawnSync("git", ["rev-parse", "--show-prefix"], { cwd: root, encoding: "utf8" });
  return !git.error && git.status === 0 && git.stdout.trim() === "";
}

/**
 * The `tsconfig.*.json` beside a package's tsconfig.json, sorted: the tracked ones when `root`
 * is the top of a git work tree (an untracked local config is not the gate's, #630), else every
 * one (a root that is no repo, or a folder inside another repo's tree, lists its directory).
 */
function extraConfigs(root, dir, tracked) {
  const isExtra = (f) => /^tsconfig\..+\.json$/.test(f);
  const git = tracked ? spawnSync("git", ["ls-files", "-z", "--", `${dir}/`], { cwd: root, encoding: "utf8" }) : undefined;
  if (!git || git.status !== 0 || git.error) return readdirSync(join(root, dir)).filter(isExtra).sort();
  return git.stdout
    .split("\0")
    .map((p) => p.slice(dir.length + 1))
    .filter((f) => isExtra(f) && existsSync(join(root, dir, f)))
    .sort();
}

const root = rootArg();
const tsc = join(createRequire(import.meta.url).resolve("typescript/package.json"), "..", "bin", "tsc");
const projects = workspacePackages(root);
const tracked = isRepoTop(root);

const GIB = 2 ** 30;
const minFreeGib = Number(process.env.FIN_TYPECHECK_MIN_FREE_GIB ?? 6);
const slowS = Number(process.env.FIN_TYPECHECK_SLOW_S ?? 120);
const gib = (bytes) => (bytes / GIB).toFixed(1);
let notedSingle = false; // the single-threaded note prints once per gate run

const violations = [];
if (projects.length === 0) violations.push("TYPECHECK_FAILED: pnpm-workspace.yaml lists no package");
for (const dir of projects) {
  if (!existsSync(join(root, dir, "tsconfig.json"))) {
    violations.push(`TYPECHECK_FAILED: ${dir}/tsconfig.json is missing`);
    continue;
  }
  const extra = extraConfigs(root, dir, tracked);
  for (const config of ["tsconfig.json", ...extra]) {
    const name = config === "tsconfig.json" ? dir : `${dir}/${config}`;
    const freeBefore = freemem();
    const single = freeBefore < minFreeGib * GIB;
    const args = [tsc, "--noEmit", ...(single ? ["--singleThreaded"] : []), "-p", join(root, dir, config)];
    const started = Date.now();
    const run = spawnSync(process.execPath, args, { cwd: root, encoding: "utf8" });
    const seconds = (Date.now() - started) / 1000;
    const mode = single ? `single-threaded, ${gib(freeBefore)} GiB free < ${minFreeGib}` : "default threads";
    if ((single && !notedSingle) || seconds >= slowS) {
      notedSingle ||= single;
      const slow = seconds >= slowS ? ` slow: ${seconds.toFixed(0)} s, free ${gib(freeBefore)} -> ${gib(freemem())} GiB;` : "";
      process.stderr.write(`typecheck: ${name}:${slow} ${mode}\n`);
    }
    if (run.status !== 0) {
      violations.push(`TYPECHECK_FAILED: ${name}\n${(run.stdout + run.stderr).trim()}`);
    }
  }
}
report(violations);
