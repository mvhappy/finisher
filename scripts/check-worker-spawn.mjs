// Workers never start processes (5C-1 plan Decision 24, spec §6.2): no process-creating API in
// `crates/fin-workers/src/` or `crates/fin-jobs/src/`, outside `test_family/` (the `test`
// family's `test.spawn` breaks the rule on purpose), `watchdog.rs` (not a worker) and the
// test-only modules of `TEST_ONLY` while they are declared under `#[cfg(test)]`. Comments
// and string literals are ignored; `.clone()` and `fn clone` are not `clone(2)`. Each finding
// is `WORKER_SPAWN <path>:<line>: <api>`; Decision 22 holds the rule at run time.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg, walk } from "./walk.mjs";

export const ROOTS = ["crates/fin-workers/src/", "crates/fin-jobs/src/"];

/** The forbidden APIs: a name for the report and its pattern (over code without comments or strings). */
export const FORBIDDEN = [
  ["std::process::Command", /\bprocess::Command\b|\bCommand::new\b|\bprocess::\{[^}]*\bCommand\b/],
  ["fork", /(?<![\w.])(?:libc::|nix::unistd::)?fork\s*\(/],
  ["vfork", /(?<![\w.])(?:libc::)?vfork\s*\(/],
  ["posix_spawn", /\bposix_spawn\w*/],
  ["exec", /(?<![\w])(?:libc::|nix::unistd::)?exec(?:v|ve|vp|vpe|l|le|lp|veat|vP)\s*\(|\.exec\s*\(|\bfexecve\b/],
  ["CreateProcess", /\bCreateProcess\w*/],
  ["ShellExecute", /\bShellExecute\w*/],
  ["clone", /\b(?:libc|nix::sched|sched)::clone3?\b|\bSYS_clone3?\b|(?<![\w.:])(?<!fn )clone3?\s*\(/],
];

/** Test-only modules that start a process of the test binary itself (#364: a unit test rerun
 * alone so it measures its own memory): skipped only while the crate root declares the module
 * under `#[cfg(test)]` right before it, so it can never reach a shipped worker. Path → [crate
 * root, module name]. */
export const TEST_ONLY = {
  "crates/fin-workers/src/test_alone.rs": ["crates/fin-workers/src/main.rs", "test_alone"],
};

/** Whether `text` names the file `base` in a literal (`#[path = "…"]`, `include!("…")`,
 * `cfg_attr(…, path = "…")`): such a file could be compiled under another module name, so its
 * `TEST_ONLY` skip no longer holds. */
export function aliases(text, base) {
  const escaped = base.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp(`"[^"\\n]*\\b${escaped}"`).test(code(text, { keepStrings: true }));
}

/** Whether `rootText` (the crate root's source) declares `name` only under `#[cfg(test)]`. */
export function testOnly(rootText, name) {
  const lines = code(rootText).split("\n").map((l) => l.trim());
  const decl = new RegExp(`^(?:pub(?:\\([^)]*\\))?\\s+)?mod\\s+${name}\\s*;$`);
  const at = lines.flatMap((l, i) => (decl.test(l) ? [i] : []));
  return at.length > 0 && at.every((i) => i > 0 && lines[i - 1] === "#[cfg(test)]");
}

/** Whether `path` (repo-relative, "/") is checked. */
export function checked(path) {
  if (!path.endsWith(".rs") || !ROOTS.some((r) => path.startsWith(r))) return false;
  return !path.includes("/test_family/") && !path.endsWith("/watchdog.rs");
}

/** `text` with comments and string and char literals blanked (newlines kept, so lines still count).
 * `keepStrings`: only comments are blanked (literals are still read, so a `//` in one is not a
 * comment). Raw strings take their `b`/`c` prefix (`br"\"`, `cr#"…"#`): a backslash escapes nothing
 * in them. */
export function code(text, { keepStrings = false } = {}) {
  let out = "";
  let i = 0;
  const blankAll = (s) => s.replace(/[^\n]/g, " ");
  const blank = keepStrings ? (s) => s : blankAll;
  while (i < text.length) {
    const c = text[i];
    const n = text[i + 1];
    if (c === "/" && n === "/") {
      const end = text.indexOf("\n", i);
      const j = end === -1 ? text.length : end;
      out += blankAll(text.slice(i, j));
      i = j;
    } else if (c === "/" && n === "*") {
      // Rust block comments nest.
      let depth = 1;
      let j = i + 2;
      while (j < text.length && depth > 0) {
        if (text[j] === "/" && text[j + 1] === "*") (depth++, (j += 2));
        else if (text[j] === "*" && text[j + 1] === "/") (depth--, (j += 2));
        else j++;
      }
      out += blankAll(text.slice(i, j));
      i = j;
    } else if ((c === "r" || ((c === "b" || c === "c") && n === "r")) && /^[bc]?r#*"/.test(text.slice(i, i + 260)) && !/\w/.test(text[i - 1] ?? "")) {
      // Up to 255 hashes (the Rust limit).
      const [open, hashes] = /^[bc]?r(#*)"/.exec(text.slice(i, i + 260));
      const close = `"${hashes}`;
      const end = text.indexOf(close, i + open.length);
      const j = end === -1 ? text.length : end + close.length;
      out += blank(text.slice(i, j));
      i = j;
    } else if (c === '"') {
      let j = i + 1;
      while (j < text.length && text[j] !== '"') j += text[j] === "\\" ? 2 : 1;
      out += blank(text.slice(i, j + 1));
      i = j + 1;
    } else if (c === "'" && /^'(?:\\.|[^\\'])'/.test(text.slice(i, i + 4))) {
      // A char literal (a lifetime has no closing quote).
      const j = text.indexOf("'", i + 2) + 1;
      out += blank(text.slice(i, j));
      i = j;
    } else {
      out += c;
      i++;
    }
  }
  return out;
}

/** The findings in one file's text. */
export function findings(path, text) {
  const out = [];
  code(text)
    .split("\n")
    .forEach((line, n) => {
      for (const [name, re] of FORBIDDEN) if (re.test(line)) out.push(`WORKER_SPAWN ${path}:${n + 1}: ${name}`);
    });
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const violations = [];
  const read = (path) => {
    try {
      return readFileSync(join(root, path), "utf8");
    } catch {
      return "";
    }
  };
  const paths = [...walk(root)].filter(checked);
  const aliased = new Set(
    Object.keys(TEST_ONLY).filter((t) => paths.some((p) => p !== t && aliases(read(p), t.split("/").pop()))),
  );
  for (const path of paths) {
    const only = TEST_ONLY[path];
    if (only !== undefined && !aliased.has(path) && testOnly(read(only[0]), only[1])) continue;
    violations.push(...findings(path, read(path)));
  }
  report(violations);
}
