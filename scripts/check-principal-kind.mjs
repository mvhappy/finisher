// Who a principal is is asked by name (arch D53, #309): under `apps/finisherd/src/` and
// `packages/contracts/src/`, a permission or identity check goes through a predicate of
// `packages/contracts/src/principal-is.ts` (`isDevice(p)`, `samePrincipal(a, b)`, ...), never an
// inline read of a principal's `kind`. Four forms are refused, each as
// `PRINCIPAL_KIND <path>:<line>: <text>`:
// - literal equality: `x.kind === "device"` (or `!==`, either side) with a principal kind;
// - switch dispatch: `switch (x.kind)` whose cases name a principal kind;
// - set or list membership: `SET.has(x.kind)`, `LIST.includes(x.kind)` where `x` is named as a
//   principal is (`p`, `principal`, `…Principal`, `owner`, `by`, `self`, `invoker`, `caller`,
//   `live`), or the list is written inline with a principal kind in it;
// - identity pairs: `a.kind !== b.kind` where either side is named so, or the line compares the
//   same two objects' `id` as well (the shape of `samePrincipal`).
// A classifier (a total mapping from kind to another vocabulary) is a named function of its own
// and carries `// kind-classifier: <what it maps to>` on its `switch` or `if`, or on the line
// above. A line of another union sharing a member name ends `// kind-check: <reason>`.
// Comment lines and tests are not read; a bare `kind` (a credential kind argument) is not a read.
// A site that waits for another branch, whose line a marker would conflict with, is in DEFERRED.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg, walk } from "./walk.mjs";

export const ROOTS = ["apps/finisherd/src/", "packages/contracts/src/"];
export const PREDICATES = "packages/contracts/src/principal-is.ts";
export const KINDS = ["anonymous", "local", "console", "device", "agent", "mcp", "plugin"];

/** Sites left for another branch to change (its line is theirs too): path and trimmed text. */
export const DEFERRED = [
  // `isDevice`: deferred until arch-309-rollback-person lands (#309).
  { path: "apps/finisherd/src/chain/resolve.ts", text: 'const restricted = p === undefined || p.kind === "device" || p.projects !== "*";' },
];

const K = KINDS.join("|");
const OBJ = String.raw`([\w$]+(?:\??\.[\w$]+)*)\??`;
const LITERAL = [new RegExp(String.raw`\.kind\s*[!=]==\s*["'](?:${K})["']`), new RegExp(String.raw`["'](?:${K})["']\s*[!=]==\s*[\w$?.]+\.kind\b`)];
const SWITCH = new RegExp(String.raw`\bswitch\s*\(\s*${OBJ}\.kind\s*\)`);
const CASE = new RegExp(String.raw`\bcase\s+["'](?:${K})["']\s*:`);
const MEMBER = new RegExp(String.raw`\.(?:has|includes)\(\s*${OBJ}\.kind\s*\)`, "g");
const INLINE_LIST = new RegExp(String.raw`\[[^\]]*["'](?:${K})["'][^\]]*\]\s*\.includes\(\s*[\w$?.]+\.kind\s*\)`);
const PAIR = new RegExp(String.raw`${OBJ}\.kind\s*[!=]==\s*${OBJ}\.kind\b`, "g");
const COMMENT = /^\s*(?:\/\/|\/\*|\*)/;
const CHECK_MARK = /\/\/\s*kind-check:\s*\S/;
const CLASSIFIER_MARK = /\/\/\s*kind-classifier:\s*\S/;

/** Whether `name`'s last member is how a principal is named. */
export function principalNamed(name) {
  const last = name.split(/\??\./).pop() ?? "";
  return /^(?:p|principal|owner|by|self|invoker|caller|live)$/.test(last) || /Principal$/.test(last);
}

/** Whether `path` (repo-relative, "/") is checked. */
export function checked(path) {
  return ROOTS.some((r) => path.startsWith(r)) && /\.tsx?$/.test(path) && !/\.test\.tsx?$/.test(path) && path !== PREDICATES;
}

const escape = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

function pairs(line) {
  for (const m of line.matchAll(PAIR)) {
    const [, a, b] = m;
    if (principalNamed(a) || principalNamed(b)) return true;
    const id = (x, y) => new RegExp(String.raw`${escape(x)}\??\.id\s*[!=]==\s*${escape(y)}\??\.id\b`);
    if (id(a, b).test(line) || id(b, a).test(line)) return true;
  }
  return false;
}

/** The `case` lines of the switch opening at `lines[i]`, up to its closing brace. */
function switchBody(lines, i) {
  let depth = 0;
  let opened = false;
  const out = [];
  for (let j = i; j < lines.length; j++) {
    out.push(lines[j]);
    for (const ch of lines[j]) {
      if (ch === "{") (depth++, (opened = true));
      else if (ch === "}") depth--;
    }
    if (opened && depth <= 0) break;
  }
  return out;
}

/** The findings in one file's text. */
export function findings(path, text) {
  const lines = text.split("\n");
  const out = [];
  lines.forEach((line, n) => {
    if (COMMENT.test(line)) return;
    const read =
      LITERAL.some((re) => re.test(line)) ||
      (SWITCH.test(line) && switchBody(lines, n).some((l) => !COMMENT.test(l) && CASE.test(l))) ||
      [...line.matchAll(MEMBER)].some((m) => principalNamed(m[1])) ||
      INLINE_LIST.test(line) ||
      pairs(line);
    if (!read) return;
    if (DEFERRED.some((d) => d.path === path && d.text === line.trim())) return;
    if (CHECK_MARK.test(line) || CLASSIFIER_MARK.test(line) || (n > 0 && /^\s*\/\/\s*kind-classifier:\s*\S/.test(lines[n - 1]))) return;
    out.push(`PRINCIPAL_KIND ${path}:${n + 1}: ${line.trim().slice(0, 120)}`);
  });
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const violations = [];
  for (const path of walk(root)) if (checked(path)) violations.push(...findings(path, readFileSync(join(root, path), "utf8")));
  if (violations.length) console.log("Ask through a predicate of packages/contracts/src/principal-is.ts, or mark a classifier (`// kind-classifier: …`) or another union (`// kind-check: <reason>`).");
  report(violations);
}
