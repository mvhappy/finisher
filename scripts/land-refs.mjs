// The paths a crate's or package's sources name (scripts/land-plan.mjs): a fixture a test reads, a
// file `include_str!` compiles in, a vendored tree a build script compiles, a script a test imports.
// A change to such a path selects the crate or package whose sources name it.
//
// Forms (refsInLine; every candidate must be a tracked file or a directory of one):
//   repo-relative        "packages/contracts/limits.json", `scripts/check-wasm-deps.mjs`
//   through `../`        "../../tests/fixtures/auth/x.json" (from the file's dir or the crate's root)
//   concat! of the crate `concat!(env!("CARGO_MANIFEST_DIR"), "/../../resources/linux/…")`
//   a binding            `let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");` … `"{root}/scripts/x.mjs"`
// A referenced module under scripts/ brings every module it imports by relative path, transitively.
// Comment lines are skipped. A reference compiled into a crate (`include_str!` and kin within the
// two lines before, outside test files, or anything in build.rs) also selects the crate's dependents.
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join, posix } from "node:path";

/** The top-level directories a repo-relative reference starts with. */
export const REF_TOP = ["apps", "packages", "crates", "third_party", "vendor", "evals", "resources", "testdata", "scripts", "examples", "tests"];
/** The source files scanned. */
export const SCANNED = /\.(rs|ts|mts|cts|mjs|cjs|js|toml|sh)$/;
const SEG = String.raw`[\w.@+-]+`;
const PATH = String.raw`${SEG}(?:/${SEG})*`;
const TOKEN = new RegExp(String.raw`\{(\w+)\}/(${PATH})|(?:^|[^\w.@+/-])(/?(?:\.\./)+${PATH}|(?:${REF_TOP.join("|")})/${PATH})`, "g");
const COMMENT = /^\s*(?:\/\/|\/\*|\*|#)/;
const BINDING = /\b(?:let|const|static)\s+(\w+)\s*(?::[^=]*)?=\s*concat!\(\s*env!\(\s*"CARGO_MANIFEST_DIR"\s*\)\s*,\s*"([^"]*)"\s*\)/g;
const INCLUDE = /\binclude(?:_str|_bytes)?!\s*\(/;

const norm = (p) => {
  const n = posix.normalize(p).replace(/\/+$/, "");
  return n === "." || n.startsWith("..") || n.startsWith("/") ? null : n;
};

/** An integration test, bench or `*_tests.rs` module: what it includes compiles into the test only. */
export const isTestFile = (path) => /(^|\/)(tests|benches)\//.test(path) || /(_tests|\/tests)\.rs$/.test(path);

/** `let x = concat!(env!("CARGO_MANIFEST_DIR"), "…")` bindings of a Rust file: name → repo-relative dir. */
export function bindingsOf(text, ownerDir) {
  const out = {};
  for (const m of text.matchAll(BINDING)) {
    const p = norm(posix.join(ownerDir, m[2].replace(/^\//, "")));
    out[m[1]] = p ?? "";
  }
  return out;
}

/**
 * The repo-relative paths one line names. `file`: its repo-relative path; `ownerDir`: its crate's or
 * package's dir; `exists(path)`: a tracked file or a directory of one; `bindings`: bindingsOf().
 */
export function refsInLine(line, { file, ownerDir, exists, bindings = {} }) {
  if (COMMENT.test(line)) return [];
  const fileDir = posix.dirname(file);
  const out = new Set();
  for (const m of line.matchAll(TOKEN)) {
    let candidates;
    if (m[1] !== undefined) {
      if (!(m[1] in bindings)) continue;
      candidates = [posix.join(bindings[m[1]] || ".", m[2])];
    } else {
      const t = m[3].replace(/\.+$/, "");
      if (t.startsWith("/")) candidates = [posix.join(ownerDir, t.slice(1))];
      else if (t.startsWith("../")) candidates = [posix.join(fileDir, t), posix.join(ownerDir, t)];
      else if (exists(norm(posix.join(ownerDir, t)) ?? "")) continue; // the crate's own `tests/…`
      else candidates = [t];
    }
    for (const c of candidates) {
      const p = norm(c);
      if (p && exists(p)) {
        out.add(p);
        break;
      }
    }
  }
  return [...out];
}

/** Whether the reference on line `i` of `lines` compiles the file into its crate. */
export function compiledIn(file, lines, i) {
  if (/(^|\/)build\.rs$/.test(file)) return true;
  if (isTestFile(file) || !file.endsWith(".rs")) return false;
  return lines.slice(Math.max(0, i - 2), i + 1).some((l) => INCLUDE.test(l));
}

/** A tracked-path test over `files` (repo-relative): a file, or a directory holding one. */
export function existsIn(files) {
  const set = new Set(files);
  const dirs = new Set();
  for (const f of files) for (let d = posix.dirname(f); d !== "."; d = posix.dirname(d)) dirs.add(d);
  const exists = (p) => set.has(p) || dirs.has(p);
  exists.isDir = (p) => dirs.has(p);
  return exists;
}

/**
 * The references in `sources` ([{path, text}] of owners' files). `owners`: [{kind, name, dir}].
 * Returns [{path, owner: {kind, name}, propagate}]: no reference to the owner's own files, nor to
 * another owner's whole directory (a generator's output dir, a prose mention) or a top-level one.
 */
export function refsOf(sources, owners, exists) {
  const ownerOf = (p) => {
    let best;
    for (const o of owners) if ((p === o.dir || p.startsWith(`${o.dir}/`)) && (!best || o.dir.length > best.dir.length)) best = o;
    return best;
  };
  const roots = new Set(owners.map((o) => o.dir));
  const seen = new Map();
  for (const { path, text } of sources) {
    const o = ownerOf(path);
    if (!o) continue;
    const lines = text.split("\n");
    const bindings = path.endsWith(".rs") ? bindingsOf(text, o.dir) : {};
    lines.forEach((line, i) => {
      for (const ref of refsInLine(line, { file: path, ownerDir: o.dir, exists, bindings })) {
        // A whole top-level directory (`crates`, from `../..` and a join) names no file.
        const topDir = !ref.includes("/") && (exists.isDir?.(ref) ?? !ref.includes("."));
        if (topDir || ref === o.dir || ref.startsWith(`${o.dir}/`) || roots.has(ref)) continue;
        const propagate = o.kind === "crate" && compiledIn(path, lines, i);
        const key = `${o.kind}\0${o.name}\0${ref}`;
        const had = seen.get(key);
        if (!had) seen.set(key, { path: ref, owner: { kind: o.kind, name: o.name }, propagate });
        else if (propagate) had.propagate = true;
      }
    });
  }
  return [...seen.values()];
}

const IMPORT = /(?:\bfrom\s*|\bimport\s*\(\s*|\bimport\s+)["'](\.{1,2}\/[^"']+)["']/g;
/** The directory whose modules import one another by relative path (a test reading one script
 * depends on every script it imports, transitively). */
export const SCRIPT_DIR = "scripts/";

/** The relative imports of a module's text that name tracked files: repo-relative paths. */
export function importsOf(path, text, exists) {
  const out = [];
  for (const m of text.matchAll(IMPORT)) {
    const p = norm(posix.join(posix.dirname(path), m[1]));
    if (p && exists(p) && !exists.isDir?.(p)) out.push(p);
  }
  return out;
}

/** `refs` with every module a referenced module imports, transitively (`imports`: path → paths),
 * referenced by the same owner the same way. */
export function closeOverImports(refs, imports) {
  const out = new Map(refs.map((r) => [`${r.owner.kind}\0${r.owner.name}\0${r.path}`, r]));
  for (const r of refs) {
    const stack = [...(imports.get(r.path) ?? [])];
    const seen = new Set([r.path]);
    while (stack.length) {
      const p = stack.pop();
      if (seen.has(p)) continue;
      seen.add(p);
      const key = `${r.owner.kind}\0${r.owner.name}\0${p}`;
      if (!out.has(key)) out.set(key, { path: p, owner: r.owner, propagate: r.propagate });
      stack.push(...(imports.get(p) ?? []));
    }
  }
  return [...out.values()];
}

/** The references of every tracked crate and package source in `root`. */
export function scanRefs(root, crates, packages) {
  const owners = [...crates.map((c) => ({ kind: "crate", name: c.name, dir: c.dir })), ...packages.map((p) => ({ kind: "package", name: p.name, dir: p.dir }))];
  const ls = spawnSync("git", ["ls-files", "-z"], { cwd: root, encoding: "utf8", maxBuffer: 1 << 30 });
  if (ls.status !== 0) throw new Error(`git ls-files failed: ${ls.stderr}`);
  const files = ls.stdout.split("\0").filter(Boolean);
  const dirs = owners.map((o) => `${o.dir}/`);
  const sources = files
    .filter((f) => SCANNED.test(f) && !f.includes("/generated/") && dirs.some((d) => f.startsWith(d)))
    .map((path) => {
      try {
        return { path, text: readFileSync(join(root, path), "utf8") };
      } catch {
        return null; // a submodule pointer or a link
      }
    })
    .filter(Boolean);
  const exists = existsIn(files);
  const imports = new Map();
  for (const f of files) {
    if (!f.startsWith(SCRIPT_DIR) || !/\.(mjs|cjs|js|ts|mts)$/.test(f)) continue;
    try {
      imports.set(f, importsOf(f, readFileSync(join(root, f), "utf8"), exists));
    } catch {
      // a link or an unreadable file: no imports
    }
  }
  return closeOverImports(refsOf(sources, owners, exists), imports);
}
