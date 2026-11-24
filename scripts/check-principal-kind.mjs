// Who a principal is is asked by name (arch D53, #309): under `apps/finisherd/src/` and
// `packages/contracts/src/`, a permission or identity check goes through a predicate of
// `packages/contracts/src/principal-is.ts` (`isDevice(p)`, `samePrincipal(a, b)`, ...), never an
// inline read of a principal's `kind`. Four forms are refused, each as
// `PRINCIPAL_KIND <path>:<line>: <text>`:
// - literal equality: `x.kind === "device"` (or `!==`, `==`, `!=`, either side) with a principal
//   kind, or the same on a name destructured from a principal (`const { kind } = principal`,
//   `{ kind: k }`) anywhere later in that file;
// - switch dispatch: `switch (x.kind)` whose cases name a principal kind;
// - set or list membership: `SET.has(x.kind)`, `LIST.includes(x.kind)` where `x` is named as a
//   principal is (`p`, `principal`, `…Principal`, `owner`, `by`, `self`, `invoker`, `caller`,
//   `live`), or the list is written inline with a principal kind in it;
// - identity pairs: `a.kind !== b.kind` where either side is named so, or the line compares the
//   same two objects' `id` as well (the shape of `samePrincipal`).
// Whether a person is present is asked too (#242, #579): a read of a principal's `human` alone
// (`p.human`, `by.human`, named as above, `principalOf(o).human`, `askerOf(o).human`, or
// `const { human } = p`) is refused as `PRINCIPAL_HUMAN <path>:<line>: <text>`,
// for a person's key from an agent's process is `human` as well; ask `personPresent` (the
// chain's origin) instead. A copy into a field (`human: p.human`) is not a read. A rule that
// rightly reads `human` alone (a display rule, a check behind the chain's human-only rule)
// carries `// person-check: <reason>` on its line or the line above.
// A classifier (a total mapping from kind to another vocabulary) is a named function of its own
// and carries `// kind-classifier: <what it maps to>` on its `switch` or `if`, or on the line
// above. A line of another union sharing a member name ends `// kind-check: <reason>`.
// Comment lines and tests are not read; a bare `kind` not destructured from a principal (a
// credential kind argument) is not a read. A site that waits for another branch, whose line a
// marker would conflict with, is in DEFERRED.
// Limits (a line-level scan, not a type check): a comparison split across lines, a kind used as
// an index (`COUNT[p.kind]`), a `new Set([...]).has(x.kind)` whose object is not named as a
// principal, `p["human"]`, a field copy that computes (`human: p.human && x`), and folders
// outside ROOTS are not read; review catches those.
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
  // `isAgentSession`: deferred until arch-309-rollback-person lands (#309).
  { path: "apps/finisherd/src/agent/rules.ts", text: 'if (input.principal.kind !== "agent") return undefined;' },
];

const K = KINDS.join("|");
const OBJ = String.raw`([\w$]+(?:\??\.[\w$]+)*)\??`;
const LITERAL = [new RegExp(String.raw`\.kind\s*[!=]==?\s*["'](?:${K})["']`), new RegExp(String.raw`["'](?:${K})["']\s*[!=]==?\s*[\w$?.]+\.kind\b`)];
/** `{ ..., kind, ... } = <obj>` or `{ kind: alias } = <obj>`: the name bound and the object. */
const DESTRUCTURE = new RegExp(String.raw`\{([^{}]*)\}\s*=\s*${OBJ}\s*[;,)]?`);
const SWITCH = new RegExp(String.raw`\bswitch\s*\(\s*${OBJ}\.kind\s*\)`);
const CASE = new RegExp(String.raw`\bcase\s+["'](?:${K})["']\s*:`);
const MEMBER = new RegExp(String.raw`\.(?:has|includes)\(\s*${OBJ}\.kind\s*\)`, "g");
const INLINE_LIST = new RegExp(String.raw`\[[^\]]*["'](?:${K})["'][^\]]*\]\s*\.includes\(\s*[\w$?.]+\.kind\s*\)`);
const PAIR = new RegExp(String.raw`${OBJ}\.kind\s*[!=]==\s*${OBJ}\.kind\b`, "g");
const COMMENT = /^\s*(?:\/\/|\/\*|\*)/;
const CHECK_MARK = /\/\/\s*kind-check:\s*\S/;
const HUMAN = /([\w$]+(?:\??\.[\w$]+)*?)\??\.human\b/g;
const PERSON_MARK = /\/\/\s*person-check:\s*\S/;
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

/** The names `line` binds to a principal's `kind` by destructuring (`{ kind }`, `{ kind: k }`). */
function kindAliases(line) {
  const m = DESTRUCTURE.exec(line);
  if (m === null || !principalNamed(m[2])) return [];
  return m[1]
    .split(",")
    .map((part) => /^\s*kind\s*(?::\s*([\w$]+))?\s*(?:=.*)?$/.exec(part))
    .filter((x) => x !== null)
    .map((x) => x[1] ?? "kind");
}

/** Whether `line` compares one of `aliases` with a principal-kind literal. */
function aliasRead(line, aliases) {
  return aliases.some((a) => {
    const n = escape(a);
    return (
      new RegExp(String.raw`(?<![\w$.])${n}\s*[!=]==?\s*["'](?:${K})["']`).test(line) ||
      new RegExp(String.raw`["'](?:${K})["']\s*[!=]==?\s*${n}(?![\w$])`).test(line)
    );
  });
}

const HUMAN_CALL = /\b(?:principalOf|askerOf)\([^()]*\)\??\.human\b/;

/** Whether `line` reads a principal's `human` alone (not a copy into a `human:` field). */
function humanRead(line) {
  const code = line.replace(/\/\/.*$/, "");
  const d = DESTRUCTURE.exec(code);
  if (d !== null && principalNamed(d[2]) && d[1].split(",").some((part) => /^\s*human\s*(?::|=|$)/.test(part))) return true;
  return HUMAN_CALL.test(code) || [...code.matchAll(HUMAN)].some((m) => principalNamed(m[1]) && !/\bhuman\s*:\s*$/.test(code.slice(0, m.index)));
}

/** The findings in one file's text. */
export function findings(path, text) {
  const lines = text.split("\n");
  const out = [];
  const aliases = [];
  lines.forEach((line, n) => {
    if (COMMENT.test(line)) return;
    if (humanRead(line) && !PERSON_MARK.test(line) && !(n > 0 && /^\s*\/\/\s*person-check:\s*\S/.test(lines[n - 1]))) {
      out.push(`PRINCIPAL_HUMAN ${path}:${n + 1}: ${line.trim().slice(0, 120)}`);
    }
    aliases.push(...kindAliases(line));
    const read =
      LITERAL.some((re) => re.test(line)) ||
      aliasRead(line, aliases) ||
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
  if (violations.length) console.log("Ask through a predicate of packages/contracts/src/principal-is.ts (a person present: personPresent), or mark a classifier (`// kind-classifier: …`), another union (`// kind-check: <reason>`) or a rule that reads `human` alone (`// person-check: <reason>`).");
  report(violations);
}
