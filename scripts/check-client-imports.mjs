// The client's imports (sp9 spec X1, plan Task 5): the page never loads `effect`, which is large,
// and its first load has a budget. So the client reads the contracts only through their page-safe
// entry, `@finisher/contracts/page` and its sub-paths, whose files are plain data and types
// (scripts/page-contracts.test.mjs walks their import graph). Plain Node over source text:
// nothing is built.
//
// Read: every source file under apps/client and packages/client-core, tests, specs and config
// files included (a test that loads `effect` hides a dependency the page would then need).
// Every way of naming a module is read (client-imports/imports.mjs): `import`, `import type`,
// `export … from`, `import()`, `require` (also one `createRequire` made, called at once or by a
// name of the same file), a test double's `importActual`, and the bundler's own
// two, `import.meta.glob` and `new URL(<path>, import.meta.url)`. A query after a name (`?worker`,
// `?raw`) is not part of it. Each finding is `<path>:<line>: <RULE>: <what>`; after them, once
// per rule, what to import instead.
// - CLIENT_IMPORT_EFFECT: `effect`, `effect/<path>` or an `@effect/<package>`.
// - CLIENT_IMPORT_CONTRACTS: `@finisher/contracts` or a path of it that is not a page export.
//   The page exports are the keys `./page` and `./page/<name>` of the contracts' package.json.
// - CLIENT_IMPORT_ESCAPES: a relative or absolute path that leaves the file's own package, which
//   would reach another package's files around its exports. A glob from the bundler's root
//   (`/src/**`) is one: write it relative to the file.
// - CLIENT_IMPORT_COMPUTED: a module named by an expression, unless its fixed start is a relative
//   path that stays inside the package (a catalogue loaded by locale) and no fixed text after
//   it holds `..`, which could climb back out.
// There is no comment that silences a finding.
// Limits: what a bundler alias, a package.json `imports` entry or a tsconfig `paths` entry maps a
// name to is not read, and what another package imports is its own (the built page's module list
// is the client's own test).
import { readFileSync } from "node:fs";
import { join, posix } from "node:path";
import { importsOf } from "./client-imports/imports.mjs";
import { parseSource, SOURCE } from "./i18n/source.mjs";
import { report, rootArg, walk } from "./walk.mjs";

/** The packages whose code runs in the page. */
export const CLIENT = ["apps/client/", "packages/client-core/"];
export const CONTRACTS = "@finisher/contracts";
const MANIFEST = "packages/contracts/package.json";

/** The contracts' page exports as module names, from its package.json; none when the tree has no contracts. */
export function pageExports(root) {
  let manifest;
  try {
    manifest = JSON.parse(readFileSync(join(root, MANIFEST), "utf8"));
  } catch (e) {
    if (e.code === "ENOENT") return [];
    throw e;
  }
  return Object.keys(manifest.exports ?? {})
    .filter((key) => key === "./page" || key.startsWith("./page/"))
    .map((key) => CONTRACTS + key.slice(1));
}

const isEffect = (source) => source === "effect" || source.startsWith("effect/") || source.startsWith("@effect/");
/** A file named by its place. Other schemes (`node:`, `data:`, a bundler's `virtual:`) name no file of the repository. */
const isPath = (source) => source.startsWith(".") || source.startsWith("/") || source.startsWith("file:");
/** Whether the relative path `to`, written in `path`, stays inside `home` (the package's folder, `/`-terminated). */
const inside = (home, path, to) => to.startsWith(".") && `${posix.normalize(posix.join(posix.dirname(path), to))}/`.startsWith(home);

/** The rule a named module breaks in the file `path` of the package `home`, if any. */
function ruleOf(home, path, { source: written, start, climbs }, allowed) {
  if (written === undefined) return inside(home, path, start) && !climbs ? undefined : "CLIENT_IMPORT_COMPUTED";
  // A bundler's query (`?worker`, `?raw`, `?url`) says how to load the module, not which one.
  const source = written.replace(/[?#].*$/s, "");
  if (isEffect(source)) return "CLIENT_IMPORT_EFFECT";
  if (source === CONTRACTS || source.startsWith(`${CONTRACTS}/`)) return allowed.has(source) ? undefined : "CLIENT_IMPORT_CONTRACTS";
  if (isPath(source)) return inside(home, path, source) ? undefined : "CLIENT_IMPORT_ESCAPES";
  return undefined;
}

/** What to do instead, by rule, in the order the closing lines are printed. */
const instead = (page) => ({
  CLIENT_IMPORT_PARSE: "fix the syntax; if the repository now uses syntax the scanner does not read, add its plugin to parseSource in scripts/i18n/source.mjs.",
  CLIENT_IMPORT_EFFECT:
    `the page does not load effect (sp9 spec X1): take a contract's types, rules and tables from ${CONTRACTS}/page, which holds them as plain data.` +
    " A value the page must check is checked by a function of the client, not by a schema.",
  CLIENT_IMPORT_CONTRACTS:
    `the client imports the contracts' page exports only: ${page.join(", ") || "(none in this tree)"}.` +
    " What is missing there is added to the page entry (packages/contracts/scripts/generate-page.mjs, or a file under packages/contracts/src/page/), never imported around it.",
  CLIENT_IMPORT_ESCAPES: "import another package by its name and one of its exports; a path into its files skips what the package chose to export.",
  CLIENT_IMPORT_COMPUTED: "name the module with a literal; a computed name must begin with a relative path that stays inside the package and hold no `..` after it (`./messages/${locale}.json`).",
});

/** The gate's lines for the tree at `root`: one per finding, then what to import instead, once per rule. */
export function violations(root) {
  const page = pageExports(root);
  const allowed = new Set(page);
  const findings = [];
  for (const path of [...walk(root)].sort()) {
    const home = CLIENT.find((dir) => path.startsWith(dir));
    if (home === undefined || !SOURCE.test(path)) continue;
    let ast;
    try {
      ast = parseSource(readFileSync(join(root, path), "utf8"), path);
    } catch (e) {
      if (!(e instanceof SyntaxError)) throw e;
      findings.push({ path, line: e.loc?.line ?? 1, rule: "CLIENT_IMPORT_PARSE", what: e.message });
      continue;
    }
    for (const named of importsOf(ast)) {
      const rule = ruleOf(home, path, named, allowed);
      if (rule !== undefined) findings.push({ path, line: named.line, rule, what: `${named.source === undefined ? "a module named by an expression" : JSON.stringify(named.source)} (${named.form})` });
    }
  }
  const out = findings.map((f) => `${f.path}:${f.line}: ${f.rule}: ${f.what}`);
  const found = new Set(findings.map((f) => f.rule));
  for (const [rule, text] of Object.entries(instead(page))) if (found.has(rule)) out.push(`${rule}: ${text}`);
  return out;
}

if (import.meta.main) report(violations(rootArg()));
