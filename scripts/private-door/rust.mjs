// Gate 3's Rust rules (P0 Task 2; P0 Decided here 1–2), over comment-stripped Rust with its
// `#[cfg(test)]` modules blanked. One finding per line, the first rule that matches:
// - P1 a `source` compared with a source literal (`spec.source == "bundled"`);
// - P2 a refused enum's variant (`SourceClass::Bundled`, through `use … as` aliases, and bare in a
//   file that imports the enum's variants with `use Enum::*` or `use Enum::{…}`), or a string match
//   arm on a source name (`"bundled" =>`, `"registry" | "dev" =>`). The refused enums are derived,
//   not listed: every enum with a `Bundled` or `Dev` variant declared in `ENUM_SOURCES`, minus
//   `Program` (`fin-sandbox`, `fin-jobhost`: an executable, not a plugin source);
// - P4 a publisher-scope read: `.is_reserved()`, `.is_dev()`, `.is_local()`, `.is_local_pack()`,
//   `RESERVED_PUBLISHERS`, `DEV_PUBLISHER`, `LOCAL_PUBLISHER` (a `fn is_reserved` definition is
//   not a read);
// - P5 a plugin-id literal (as in TypeScript); P6 a `BUNDLED_PLUGINS` read;
// - content: host content compiled in (`include_str!("…/templates/…")`, roles, prompts, skills),
//   which P0b moves into packs (allowed only as a debt).
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { stripRustComments } from "./strip.mjs";

export const ENUM_SOURCES = [/^crates\/fin-plugin-api\/src\//, /^crates\/fin-registry\/src\//, /^crates\/fin-node\/src\/registry\//, /^crates\/fin-core\/src\/events\//];
const NOT_SOURCE_ENUMS = new Set(["Program"]);
/** The provenance module's own answer types (`ScopeRefusal`, `ModelOrigins`) are not source vocabularies. */
const ANSWERS = "crates/fin-plugin-api/src/provenance.rs";
/** An attribute that keeps an item out of shipped code: tests, the `testing` and `test-hooks` features. */
export const TEST_CFG = /#\[cfg\((?:test|feature\s*=\s*"(?:testing|test-hooks)"|any\((?:\s*(?:test|feature\s*=\s*"(?:testing|test-hooks)")\s*,?)+\))\)\]/g;
const ENUM = /\benum\s+([A-Z]\w*)\b[^{;]*\{/g;

/** The variants of every enum in `text` (stripped): `[{ name, variants }]`. */
export function enumsOf(text) {
  const out = [];
  for (const m of text.matchAll(ENUM)) {
    let depth = 1;
    let i = m.index + m[0].length;
    const start = i;
    while (i < text.length && depth > 0) depth += text[i] === "{" ? 1 : text[i] === "}" ? -1 : 0, i++;
    const body = text.slice(start, i - 1);
    // Variants: names at the body's own depth, after attributes.
    const variants = [];
    let d = 0;
    let token = "";
    for (const c of body.replace(/#\[[^\]]*\]/g, " ")) {
      if (c === "{" || c === "(") d++;
      else if (c === "}" || c === ")") d--;
      else if (d === 0) {
        token += c;
        continue;
      }
      token = flush(token, variants);
    }
    flush(token, variants);
    out.push({ name: m[1], variants });
  }
  return out;
}

function flush(token, variants) {
  for (const part of token.split(",")) {
    const name = /^\s*([A-Z]\w*)/.exec(part)?.[1];
    if (name && !variants.includes(name)) variants.push(name);
  }
  return "";
}

/** The refused enums of the repository: name -> variants. */
export function refusedEnums(root, files) {
  const out = new Map();
  for (const p of files.filter((f) => f.endsWith(".rs") && f !== ANSWERS && ENUM_SOURCES.some((r) => r.test(f)) && existsSync(join(root, f)))) {
    for (const e of enumsOf(stripRustComments(readFileSync(join(root, p), "utf8")))) {
      if (NOT_SOURCE_ENUMS.has(e.name)) continue;
      if (e.variants.includes("Bundled") || e.variants.includes("Dev")) out.set(e.name, [...new Set([...(out.get(e.name) ?? []), ...e.variants])]);
    }
  }
  return out;
}

/** `text` (stripped) with every test-only item (`TEST_CFG`) blanked, to its `;` or its block's end. */
export function blankTests(text) {
  let out = text;
  for (const m of [...text.matchAll(TEST_CFG)].reverse()) {
    const at = m.index;
    const open = out.indexOf("{", at);
    const semi = out.indexOf(";", at);
    let i;
    if (semi !== -1 && (open === -1 || semi < open)) i = semi + 1;
    else if (open !== -1) {
      let depth = 0;
      i = open;
      do depth += out[i] === "{" ? 1 : out[i] === "}" ? -1 : 0, i++;
      while (i < out.length && depth > 0);
    } else continue;
    out = out.slice(0, at) + out.slice(at, i).replace(/[^\n]/g, " ") + out.slice(i);
  }
  return out;
}

/** The module files a test-only `mod name;` in `path` (stripped `text`) declares. */
export function testModules(path, text) {
  const dir = path.slice(0, path.lastIndexOf("/") + 1);
  const own = /\/(?:mod|lib|main)\.rs$/.test(path) ? dir : `${path.slice(0, -3)}/`;
  const out = [];
  for (const m of text.matchAll(new RegExp(String.raw`${TEST_CFG.source}\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;`, "g"))) out.push(`${own}${m[1]}.rs`, `${own}${m[1]}/mod.rs`);
  return out;
}

/** The module name other files reach `path`'s items by (`foo` for `foo.rs` and `foo/mod.rs`). */
export function moduleName(path) {
  const parts = path.replace(/\.rs$/, "").split("/");
  const last = parts.pop();
  return last === "mod" || last === "lib" || last === "main" ? parts.pop() : last;
}

const LIT = "bundled|registry|dev|local";
const P1 = [new RegExp(String.raw`\bsource(?:\.kind)?\s*[!=]=\s*"(?:${LIT})"`), new RegExp(String.raw`"(?:${LIT})"\s*[!=]=\s*[\w.]*\bsource\b`)];
const ARM = /(?:^|[|(,])\s*"(?:bundled|registry|dev)"\s*(?:\||=>)/;
const P4 = [/\.is_reserved\(\)/, /\.is_dev\(\)/, /\.is_local(?:_pack)?\(\)/, /\bRESERVED_PUBLISHERS\b/, /\bDEV_PUBLISHER\b/, /\bLOCAL_PUBLISHER\b/];
const P6 = /\bBUNDLED_PLUGINS\b/;
const CONTENT = /\binclude_(?:str|bytes)!\(\s*"(?:[^"]*\/)?(?:templates|roles|prompts|skills)\//;

/** The names `text` imports a refused enum as, and the enums whose variants it imports bare. */
function aliases(text, enums) {
  const as = new Map([...enums.keys()].map((e) => [e, e]));
  const bare = new Set();
  for (const m of text.matchAll(/\buse\s+([^;]+);/g)) {
    const use = m[1].replace(/\s+/g, " ");
    for (const e of enums.keys()) {
      for (const a of use.matchAll(new RegExp(String.raw`\b${e}\s+as\s+(\w+)`, "g"))) as.set(a[1], e);
      if (new RegExp(String.raw`\b${e}::(?:\*|\{)`).test(use)) bare.add(e);
    }
  }
  return { as, bare };
}

/** The findings of one Rust file's stripped `text`: `[{ line, rule, text }]`. */
export function rustFindings(text, ctx) {
  const code = blankTests(text);
  const { as, bare } = aliases(code, ctx.enums);
  const variantPath = [...as].map(([name, e]) => new RegExp(String.raw`\b${name}::(?:${ctx.enums.get(e).join("|")})\b`));
  const bareVariant = [...bare].map((e) => new RegExp(String.raw`(?<![\w:.])(?:${ctx.enums.get(e).join("|")})\b(?!\s*::)`));
  const out = [];
  code.split("\n").forEach((line, i) => {
    if (/^\s*use\b/.test(line)) return;
    let rule;
    if (P1.some((r) => r.test(line))) rule = "P1";
    else if (variantPath.some((r) => r.test(line)) || bareVariant.some((r) => r.test(line)) || ARM.test(line)) rule = "P2";
    else if (P4.some((r) => r.test(line)) && !/\bfn\s+is_(?:reserved|dev|local|local_pack)\b/.test(line)) rule = "P4";
    else if (ctx.p5(line)) rule = "P5";
    else if (P6.test(line)) rule = "P6";
    else if (CONTENT.test(line)) rule = "content";
    if (rule !== undefined) out.push({ line: i + 1, rule, text: line.trim() });
  });
  return out;
}

/** The name a Rust `line` binds, and whether it is public. */
export function rustBindingOf(line) {
  const m = /^\s*(pub(?:\([^)]*\))?\s+)?(?:const|static)\s+(?:mut\s+)?([A-Za-z_]\w*)/.exec(line) ?? /^\s*()let\s+(?:mut\s+)?([a-z_]\w*)\b/.exec(line);
  return m ? { name: m[2], exported: (m[1] ?? "").startsWith("pub") } : undefined;
}
