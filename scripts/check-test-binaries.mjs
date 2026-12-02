// A crate whose integration tests share one binary (#1047) leaves none of them out. Such a crate
// sets `autotests = false` and lists its `[[test]]` targets; one of them (`tests/all.rs`) holds a
// `#[path = "<file>.rs"] mod <name>;` line per test file, so cargo compiles the shared code once
// instead of once per binary. Without autodiscovery, a `tests/*.rs` that no target names would
// never compile and its tests would never run, unseen. For each such crate:
// - every `tests/*.rs` and `tests/<dir>/main.rs` is a `[[test]]` path or the file of a `#[path]`
//   mod line of one, and not both (it would run twice);
// - every `#[path]` mod line names a file that exists, at most once, that needs no process of its
//   own (`alone`: it runs its binary again, installs a global allocator, or sets env or cwd);
// - a binary that holds `#[path]` mod lines holds only those, plain `mod <name>;` lines (a support
//   module the files reach as `crate::<name>`), attributes, comments and blank lines.
// Findings: `TEST_BINARIES crates/<name>: ...`.
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg } from "./walk.mjs";

/** `{ autotests, tests }` of a Cargo.toml: `autotests = false` in `[package]`, and each `[[test]]` path. */
export function manifest(toml) {
  let section = "";
  let autotests = true;
  const tests = [];
  let cur = null;
  for (const line of toml.split("\n")) {
    const header = line.match(/^\s*(\[\[?[^\]]+\]\]?)\s*(#.*)?$/);
    if (header) {
      section = header[1].replace(/\s+/g, "");
      cur = section === "[[test]]" ? { name: null, path: null } : null;
      if (cur) tests.push(cur);
      continue;
    }
    if (section === "[package]" && /^\s*autotests\s*=\s*false\b/.test(line)) autotests = false;
    if (!cur) continue;
    const kv = line.match(/^\s*(name|path)\s*=\s*"([^"]+)"/);
    if (kv) cur[kv[1]] = kv[2];
  }
  return { autotests, tests: tests.map((t) => t.path ?? (t.name ? `tests/${t.name}.rs` : null)).filter(Boolean) };
}

const PATH_ATTR = /^\s*#\[path\s*=\s*"([^"]+)"\]\s*/;
const MOD = /^\s*(pub\s+)?mod\s+\w+\s*;\s*(\/\/.*)?$/;
const OTHER_ATTR = /^\s*#!?\[[^\]]*\]\s*$/;
const COMMENT = /^\s*(\/\/.*)?$/;

/**
 * The `#[path]` mod files of a binary's text (relative to its directory), and its other lines. A
 * `#[path = "x.rs"]` is followed by its `mod x;` on the same line or (rustfmt's form) the next.
 */
export function modLines(text) {
  const files = [];
  const other = [];
  let pending = null;
  text.split("\n").forEach((line, i) => {
    const attr = line.match(PATH_ATTR);
    if (attr) {
      if (pending) other.push(`${pending.at}: #[path = "${pending.file}"] with no mod after it`);
      const rest = line.slice(attr[0].length);
      if (rest === "") pending = { file: attr[1], at: i + 1 };
      else if (MOD.test(rest)) files.push(attr[1]);
      else other.push(`${i + 1}: ${line.trim()}`);
      return;
    }
    if (pending) {
      if (MOD.test(line)) files.push(pending.file);
      else other.push(`${pending.at}: #[path = "${pending.file}"] with no mod after it`);
      pending = null;
      if (MOD.test(line)) return;
    }
    if (!MOD.test(line) && !OTHER_ATTR.test(line) && !COMMENT.test(line)) other.push(`${i + 1}: ${line.trim()}`);
  });
  if (pending) other.push(`${pending.at}: #[path = "${pending.file}"] with no mod after it`);
  return { files, other };
}

/**
 * Why a test file needs a process of its own (`cargo test` runs a binary's tests as threads of one
 * process): it runs its own binary again (`current_exe`; in a shared binary its test names gain a
 * module prefix, so a filter such as `--exact <name>` matches nothing), installs a global
 * allocator (it would count every test's allocations), or changes the process's environment or
 * working directory under the other tests.
 */
export function alone(text) {
  const out = [];
  if (/\bcurrent_exe\s*\(/.test(text)) out.push("runs its own binary again (current_exe): a filter such as --exact <name> would match nothing in a shared binary");
  if (/#\[global_allocator\]/.test(text)) out.push("installs a #[global_allocator]: it would count every test of a shared binary");
  if (/\b(set_var|remove_var|set_current_dir)\s*\(/.test(text)) out.push("changes the process's environment or working directory under the other tests of a shared binary");
  return out;
}

/** The findings for the tree at `root`. */
export function findings(root) {
  const out = [];
  const crates = join(root, "crates");
  const names = existsSync(crates) ? readdirSync(crates, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name).sort() : [];
  for (const name of names) {
    const toml = join(crates, name, "Cargo.toml");
    if (!existsSync(toml)) continue;
    const { autotests, tests } = manifest(readFileSync(toml, "utf8"));
    if (autotests) continue;
    const at = (what) => out.push(`TEST_BINARIES crates/${name}: ${what}`);
    const dir = join(crates, name, "tests");
    const covered = new Map(); // tests/<file> -> how many targets compile it
    const add = (file) => covered.set(file, (covered.get(file) ?? 0) + 1);
    for (const path of tests) {
      if (!path.startsWith("tests/")) continue;
      add(path);
      const file = join(crates, name, path);
      if (!existsSync(file)) continue; // cargo itself refuses a missing target
      const { files, other } = modLines(readFileSync(file, "utf8"));
      if (files.length === 0) continue;
      for (const l of other) at(`${path} holds only mod lines; line ${l}`);
      const seen = new Set();
      for (const f of files) {
        const rel = `tests/${f}`;
        if (f.includes("/") || !f.endsWith(".rs")) at(`${path}: #[path = "${f}"] must name a .rs file beside it`);
        else if (!existsSync(join(dir, f))) at(`${path}: #[path = "${f}"] names no file`);
        else for (const why of alone(readFileSync(join(dir, f), "utf8"))) at(`${path}: tests/${f} ${why}; give it a [[test]] of its own`);
        if (seen.has(f)) at(`${path}: ${f} is listed twice`);
        else add(rel);
        seen.add(f);
      }
    }
    const entries = existsSync(dir) ? readdirSync(dir, { withFileTypes: true }) : [];
    const files = entries.filter((e) => e.isFile() && e.name.endsWith(".rs")).map((e) => e.name).sort();
    for (const f of files) {
      const n = covered.get(`tests/${f}`) ?? 0;
      if (n === 0) at(`tests/${f} is in no test binary (autotests = false): add \`#[path = "${f}"]\` and \`mod ${f.slice(0, -3)};\` to tests/all.rs, or a [[test]] for it`);
      if (n > 1) at(`tests/${f} is compiled by ${n} test binaries: its tests would run ${n} times`);
    }
    // A multi-file test (`tests/<dir>/main.rs`, a binary of its own under autodiscovery) needs its [[test]].
    for (const d of entries.filter((e) => e.isDirectory()).map((e) => e.name).sort()) {
      if (existsSync(join(dir, d, "main.rs")) && !covered.has(`tests/${d}/main.rs`)) at(`tests/${d}/main.rs is in no test binary (autotests = false): add a [[test]] for it`);
    }
  }
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) report(findings(rootArg()));
