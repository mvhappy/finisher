// The library-reader gate (plan 5D Decision 21): clippy's `disallowed-methods` keeps every
// path-based read out of the crates that handle library paths, and this script keeps the gate
// itself honest:
// - each listed crate that exists has a `clippy.toml` naming every method in DISALLOWED;
// - every `allow`/`expect` of `clippy::disallowed_methods` in any crate sits in a file that its
//   crate's `crates/<crate>/clippy-allow.json` lists (an exact file, or a directory, relative to
//   the crate) with a reason;
// - every entry of a list still covers such a site, inside its own crate;
// - no central `scripts/clippy-allow.json` comes back (#230: every crate appended to it), no list
//   sits anywhere else (it would never be read), and no list names a path twice.
// Each breach is CLIPPY_CONFIG, CLIPPY_ALLOW_UNLISTED, CLIPPY_ALLOW_STALE, CLIPPY_ALLOW_WRONG_CRATE,
// CLIPPY_ALLOW_DUPLICATE, CLIPPY_ALLOW_CENTRAL or CLIPPY_ALLOW_MISPLACED. The lint itself runs in `pnpm gates` (`cargo clippy -D
// clippy::disallowed_methods` over `CRATES`).
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join, posix } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg, walk } from "./walk.mjs";

/** The crates that handle library paths (each is checked once it exists). */
export const CRATES = ["fin-library", "fin-workers", "fin-node", "fin-media", "fin-analyze", "fin-audio"];

/** The methods no library reader may call (Decision 21). */
export const DISALLOWED = [
  "std::fs::File::open",
  "std::fs::OpenOptions::open",
  "std::fs::metadata",
  "std::fs::symlink_metadata",
  "std::fs::canonicalize",
  "std::fs::read",
  "std::fs::read_to_string",
  "std::fs::read_dir",
  "std::fs::read_link",
  "std::path::Path::exists",
  "std::path::Path::try_exists",
  "std::path::Path::is_file",
  "std::path::Path::is_dir",
  "std::path::Path::is_symlink",
  "std::path::Path::metadata",
  "std::path::Path::symlink_metadata",
  "std::path::Path::canonicalize",
  "std::path::Path::read_dir",
  "std::path::Path::read_link",
  "dunce::canonicalize",
];

/** The crates that exist under `root`. */
export function listedCrates(root) {
  return CRATES.filter((c) => existsSync(join(root, "crates", c, "Cargo.toml")));
}

const ALLOW = /(?:allow|expect)\s*\(([^)]*)\)/g;

/** Whether `source` allows the lint (comments do not count). */
export function allowsLint(source) {
  const code = source.replace(/\/\/[^\n]*/g, "");
  for (const m of code.matchAll(ALLOW)) if (m[1].includes("clippy::disallowed_methods")) return true;
  return false;
}

/** The retired central list (#230). */
const CENTRAL = "scripts/clippy-allow.json";
const listOf = (crate) => `crates/${crate}/clippy-allow.json`;

/**
 * Each crate's usable entries, keyed by crate directory name. A malformed list, an entry without
 * a path and a reason, and a path that is not inside its crate are reported to `out` and dropped.
 */
export function allowLists(root, out) {
  const lists = new Map();
  const dir = join(root, "crates");
  const crates = existsSync(dir) ? readdirSync(dir, { withFileTypes: true }).filter((d) => d.isDirectory()).map((d) => d.name).sort() : [];
  for (const crate of crates) {
    const file = join(dir, crate, "clippy-allow.json");
    if (!existsSync(file)) continue;
    let entries;
    try {
      entries = JSON.parse(readFileSync(file, "utf8"));
    } catch {
      entries = undefined;
    }
    if (!Array.isArray(entries)) {
      out.push(`CLIPPY_CONFIG: ${listOf(crate)} is not a JSON array of {path, reason} entries`);
      continue;
    }
    const kept = [];
    const paths = new Set();
    for (const e of entries) {
      if (typeof e?.path !== "string" || typeof e.reason !== "string" || !e.reason.trim()) {
        out.push(`CLIPPY_CONFIG: ${listOf(crate)} entry without a path and a reason: ${JSON.stringify(e)}`);
        continue;
      }
      const norm = posix.normalize(e.path);
      if (e.path.startsWith("/") || norm === ".." || norm.startsWith("../") || norm.startsWith("crates/")) {
        out.push(`CLIPPY_ALLOW_WRONG_CRATE: ${listOf(crate)} lists ${e.path}, which is not inside crates/${crate}; paths are relative to the crate, and each crate lists its own files`);
        continue;
      }
      const key = norm.replace(/\/$/, "");
      if (paths.has(key)) {
        out.push(`CLIPPY_ALLOW_DUPLICATE: ${listOf(crate)} lists ${e.path} twice; give it one entry with both reasons`);
        continue;
      }
      paths.add(key);
      kept.push(e);
    }
    lists.set(crate, kept);
  }
  return lists;
}

export function check(root) {
  const out = [];
  for (const c of listedCrates(root)) {
    const file = join(root, "crates", c, "clippy.toml");
    if (!existsSync(file)) {
      out.push(`CLIPPY_CONFIG: crates/${c} has no clippy.toml (disallowed-methods, Decision 21)`);
      continue;
    }
    const text = readFileSync(file, "utf8");
    for (const p of DISALLOWED) {
      if (!text.includes(`path = "${p}"`)) out.push(`CLIPPY_CONFIG: crates/${c}/clippy.toml does not disallow ${p}`);
    }
  }
  if (existsSync(join(root, CENTRAL)))
    out.push(`CLIPPY_ALLOW_CENTRAL: ${CENTRAL} is retired; list each allow in its crate's crates/<crate>/clippy-allow.json, relative to the crate`);
  const lists = allowLists(root, out);
  const covers = (entry, rel) => rel === entry.path || rel.startsWith(`${entry.path.replace(/\/$/, "")}/`);
  const used = new Set();
  for (const file of walk(root)) {
    if (file === "clippy-allow.json" || file.endsWith("/clippy-allow.json")) {
      if (file !== CENTRAL && !/^crates\/[^/]+\/clippy-allow\.json$/.test(file))
        out.push(`CLIPPY_ALLOW_MISPLACED: ${file} is never read; a list lives at crates/<crate>/clippy-allow.json`);
      continue;
    }
    if (!file.endsWith(".rs") || !file.startsWith("crates/")) continue;
    if (!allowsLint(readFileSync(join(root, file), "utf8"))) continue;
    const [, crate, ...rest] = file.split("/");
    const rel = rest.join("/");
    const hit = (lists.get(crate) ?? []).filter((e) => covers(e, rel));
    if (hit.length === 0)
      out.push(`CLIPPY_ALLOW_UNLISTED: ${file} allows clippy::disallowed_methods; list ${rel} in ${listOf(crate)} with a reason`);
    for (const e of hit) used.add(e);
  }
  for (const [crate, entries] of lists) {
    for (const e of entries) if (!used.has(e)) out.push(`CLIPPY_ALLOW_STALE: ${listOf(crate)} lists ${e.path}, which allows nothing`);
  }
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) report(check(rootArg()));
