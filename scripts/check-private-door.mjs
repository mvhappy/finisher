// fc §2.4 gate 3, no private door (P0 Task 1): a plugin's source (`bundled | registry | dev`) may
// change trust, never capability (fc §2.3, Decision P2), so host code asks where a plugin came
// from only through the provenance module (`apps/finisherd/src/plugins/provenance.ts`, one export
// per §2.3 row), and client code never names a bundled plugin at all (fc §14.0 answer 6).
//
// The rules are `private-door/patterns.mjs`'s. Every finding is refused as
// `PRIVATE_DOOR <path>:<line>: <rule>: <text>` unless `scripts/private-door-allow.json` allows it:
// `{ rows: { <key>: "<§2.3 row title>" }, entries: [{ path, rule, sites, row, closes?, why }] }`.
// An entry allows its rule only, up to `sites` lines in its file (a site may move within the
// file, a new one fails); an entry that matches nothing is stale; `row` is a §2.3 row key,
// `conversion` (a module that only converts one vocabulary to another) or `debt` (host content a
// task moves into a pack, which names it in `closes`). `rows` are §2.3's table rows, in order.
// A client path is never allowed P5 or P6, and an entry that tries is itself refused.
//
// Read: `.ts`, `.mts`, `.mjs`, `.js` (and `.json` under a `src/`) in host and client code;
// comments are stripped (string-aware), tests and regen's generated set are not read. Rust is
// P0 Task 2's. Limits (a line scan, not a type check): an expression split across lines, a regular
// expression literal holding a quote or `//`, and a decision on a `source` copied into a plainly
// named variable (`const s = row.source; if (s === x)`) outside plugin-row code; review catches those.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { report, rootArg, walk } from "./walk.mjs";
import { generatedPaths } from "./regen.mjs";
import { stripComments } from "./private-door/strip.mjs";
import { bindingOf, fileFindings, importsOf, uses } from "./private-door/patterns.mjs";

export const SPEC = "docs/specs/2026-11-15-plugins-first-class-design.md";
export const ALLOW = "scripts/private-door-allow.json";
export const BUNDLED = "resources/plugins/bundled";
const HOST = [/^apps\/finisherd\/src\//, /^packages\/contracts\/src\//, /^packages\/core-types\/src\//, /^packages\/fin-node\/[^/]+\.(?:d\.ts|c?js|mjs)$/];
const CLIENT = [/^apps\/finisherd\/src\/console\//, /^packages\/preview\/src\//, /^apps\/(?!finisherd\/)[^/]+\//];
const TEST = /(?:^|\/)(?:test|tests|fixtures|testdata)\/|\.test\.[cm]?[jt]s$|_test\.rs$/;
const CODE = /\.(?:[cm]?js|[cm]?ts)$/;
const CLIENT_NEVER = new Set(["P5", "P6"]);
const DEBT_CLOSER = /^\S+ Task \d+$/;

export const isClient = (p) => CLIENT.some((r) => r.test(p));
/** Plugin-row code, where a `source` member read is a plugin's (S1–S3). */
export const isPluginCode = (p) => /(?:^|\/)(?:plugins|analysis)\//.test(p) || /(?:^|\/)plugins?[^/]*$/.test(p);
const isRead = (p, generated) => !TEST.test(p) && !generated.has(p) && (CODE.test(p) || (p.endsWith(".json") && p.includes("/src/"))) && (isClient(p) || HOST.some((r) => r.test(p)));

/** fc §2.3's row titles, in order (a `(**new**, …)` note dropped). */
export function specRows(root) {
  const text = readFileSync(join(root, SPEC), "utf8");
  const start = text.indexOf("### 2.3 ");
  const end = text.indexOf("\n### ", start + 1);
  return text
    .slice(start, end)
    .split("\n")
    .filter((l) => l.startsWith("| ") && !l.startsWith("| Difference |"))
    .map((l) => l.split("|")[1].trim().replace(/\s*\(\*\*new\*\*[^)]*\)\s*$/, ""));
}

/** Every workspace package name (they are not plugin ids). */
function packageNames(root, files) {
  return new Set(files.filter((p) => /(?:^|\/)package\.json$/.test(p) && !p.includes("node_modules/")).flatMap((p) => {
    try {
      const name = JSON.parse(readFileSync(join(root, p), "utf8")).name;
      return typeof name === "string" ? [name] : [];
    } catch {
      return [];
    }
  }));
}

/** Every bundled plugin's id, in both spellings (`@finisher/speech`, `finisher/speech`). */
function bundledIds(root) {
  const dir = join(root, BUNDLED);
  if (!existsSync(dir)) return [];
  return readdirSync(dir).flatMap((d) => {
    const m = join(dir, d, "finisher-plugin.json");
    if (!existsSync(m)) return [];
    const id = String(JSON.parse(readFileSync(m, "utf8")).id ?? "");
    return id === "" ? [] : [id, id.replace(/^@/, "")];
  });
}

/** Every finding in the read files, taint included: `[{ path, line, rule, text }]`. */
export function findings(root, opts = {}) {
  const generated = opts.generated ?? generatedPaths(root);
  // A merge in progress lists an unmerged path once per stage: each file is read once.
  const files = [...new Set(walk(root))];
  const ctx = { packages: packageNames(root, files), bundledIds: bundledIds(root) };
  const read = files.filter((p) => isRead(p, generated)).map((path) => ({ path, lines: stripComments(readFileSync(join(root, path), "utf8")).split("\n") }));
  const out = [];
  const exported = new Set();
  const local = new Map();
  for (const f of read) {
    const found = fileFindings(f.lines.join("\n"), { ...ctx, pluginCode: isPluginCode(f.path) });
    for (const x of found) {
      out.push({ path: f.path, ...x });
      const b = bindingOf(f.lines[x.line - 1]);
      if (b === undefined) continue;
      if (b.exported) exported.add(b.name);
      else local.set(f.path, new Set([...(local.get(f.path) ?? []), b.name]));
    }
  }
  const flagged = new Set(out.map((x) => `${x.path}:${x.line}`));
  for (const f of read) {
    const names = new Set([...exported, ...(local.get(f.path) ?? [])]);
    for (const line of f.lines) for (const i of importsOf(line)) if (exported.has(i.from)) names.add(i.as);
    if (names.size === 0) continue;
    f.lines.forEach((line, i) => {
      if (flagged.has(`${f.path}:${i + 1}`)) return;
      if ([...names].some((n) => uses(line, n))) out.push({ path: f.path, line: i + 1, rule: "taint", text: line.trim() });
    });
  }
  return out.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : a.line - b.line));
}

/** The violations: findings no entry allows, and every entry or row the allow-list gets wrong. */
export function check(root, opts = {}) {
  const allow = JSON.parse(readFileSync(join(root, ALLOW), "utf8"));
  const rows = allow.rows ?? {};
  const out = [];
  const titles = specRows(root);
  if (JSON.stringify(Object.values(rows)) !== JSON.stringify(titles)) out.push(`PRIVATE_DOOR ${ALLOW}: rows: the rows are not fc §2.3's, in order: expected ${titles.join(" | ")}`);
  const groups = new Map();
  for (const e of allow.entries ?? []) {
    const key = `${e.path}\0${e.rule}`;
    const at = `PRIVATE_DOOR ${e.path}: ${e.rule}:`;
    if (isClient(e.path) && CLIENT_NEVER.has(e.rule)) {
      out.push(`${at} a client path is never allowed a plugin id or BUNDLED_PLUGINS (fc §14.0 answer 6)`);
      continue;
    }
    if (!(e.row in rows) && e.row !== "conversion" && e.row !== "debt") out.push(`${at} row ${e.row} is not a §2.3 row, \`conversion\` or \`debt\``);
    if (e.row === "debt" && !DEBT_CLOSER.test(e.closes ?? "")) out.push(`${at} a debt entry names the task that closes it (closes: "<plan> Task <n>")`);
    groups.set(key, (groups.get(key) ?? 0) + (Number.isInteger(e.sites) ? e.sites : 0));
  }
  const counted = new Map();
  for (const f of findings(root, opts)) {
    const key = `${f.path}\0${f.rule}`;
    if (!groups.has(key)) out.push(`PRIVATE_DOOR ${f.path}:${f.line}: ${f.rule}: ${f.text}`);
    else counted.set(key, [...(counted.get(key) ?? []), f.line]);
  }
  for (const [key, sites] of groups) {
    const [path, rule] = key.split("\0");
    const lines = counted.get(key) ?? [];
    if (lines.length === 0) out.push(`PRIVATE_DOOR ${path}: ${rule}: the entry matches no site (stale)`);
    else if (lines.length > sites) out.push(`PRIVATE_DOOR ${path}: ${rule}: ${lines.length} sites, the allow-list has ${sites} (lines ${lines.join(", ")})`);
  }
  return out;
}

if (import.meta.main) {
  const root = rootArg();
  const v = check(root);
  report(v);
  if (v.length > 0) {
    console.log(`\n${v.length} private-door finding(s): ask through apps/finisherd/src/plugins/provenance.ts, or amend fc §2.3 and allow-list the site (${ALLOW})`);
    process.exitCode = 1;
  }
}
