// A crate whose integration tests share one binary (#1047) leaves none of them out. Such a crate
// sets `autotests = false` and lists its `[[test]]` targets; one of them (`tests/all.rs`) holds a
// `#[path = "<file>.rs"] mod <name>;` line per test file, so cargo compiles the shared code once
// instead of once per binary. Without autodiscovery, a `tests/*.rs` that no target names would
// never compile and its tests would never run, unseen. For each such crate:
// - every `tests/*.rs` and `tests/<dir>/main.rs` is a `[[test]]` path or the file of a `#[path]` mod line of one, and not
//   both (it would run twice);
// - every `#[path]` mod line names a file that exists, at most once;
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

const PATH_MOD = /^\s*#\[path\s*=\s*"([^"]+)"\]\s*(pub\s+)?mod\s+\w+\s*;\s*(\/\/.*)?$/;
const PLAIN_MOD = /^\s*(#\[[^\]]*\]\s*)*(pub\s+)?mod\s+\w+\s*;\s*(\/\/.*)?$/;
const ALLOWED = /^\s*(\/\/.*|#!?\[[^\]]*\]\s*)?$/;

/** The `#[path]` mod files of a binary's text (relative to its directory), and its other lines. */
export function modLines(text) {
  const files = [];
  const other = [];
  text.split("\n").forEach((line, i) => {
    const m = line.match(PATH_MOD);
    if (m) files.push(m[1]);
    else if (!PLAIN_MOD.test(line) && !ALLOWED.test(line)) other.push(`${i + 1}: ${line.trim()}`);
  });
  return { files, other };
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
        if (seen.has(f)) at(`${path}: ${f} is listed twice`);
        else add(rel);
        seen.add(f);
      }
    }
    const entries = existsSync(dir) ? readdirSync(dir, { withFileTypes: true }) : [];
    const files = entries.filter((e) => e.isFile() && e.name.endsWith(".rs")).map((e) => e.name).sort();
    for (const f of files) {
      const n = covered.get(`tests/${f}`) ?? 0;
      if (n === 0) at(`tests/${f} is in no test binary (autotests = false): add \`#[path = "${f}"] mod ${f.slice(0, -3)};\` to tests/all.rs, or a [[test]] for it`);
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
