// The line rules of gate 3 (P0 Decided here 1–2), over comment-stripped TypeScript and JavaScript.
// One finding per line, the first rule that matches in this order:
// - P1 a `source` (or `source.kind`) compared with a source literal, either side, or a `switch`
//   on it with such a case;
// - P3 a derived bundled flag read: `.bundled`, `bundled?.(`;
// - P4 a publisher-scope read: `is_reserved(`, `is_dev(`, `is_local(`, `is_local_pack(`,
//   `RESERVED_PUBLISHERS`, `DEV_PUBLISHER`, `LOCAL_PUBLISHER`, `startsWith("@dev/")` /
//   `startsWith("@local/")`, a `"@dev/"` or `"@local/"` literal, `.publisher()` compared with a literal;
// - P5 a plugin-id literal: `"@<reserved>/<name>"` with no further `/`, not a workspace package
//   name, and every bundled manifest's id in both spellings, either one also as a qualified
//   contribution id (`"@finisher/agents:editor"`) (`finisher/speech` too; an unscoped
//   label such as `system/init` is not an id);
// - P6 a `BUNDLED_PLUGINS` read;
// - S1–S3, in plugin-row code only (`scope.mjs`, P0 Decided here 9): a `source` member read that decides (compared,
//   tested, switched on, or used as an index; a copy into a field or an argument is not a read),
//   destructuring `{ source }` or `{ bundled }`, `.includes(`/`.has(` on a source or a bundled
//   collection;
// - standIn: a field the source fixes (`treeHash`, `installedBy`, `byKind`, `byId`) compared with
//   a literal or a constant, or a `registryId` presence test, except the copy-through spread
//   `...(x.registryId === undefined ? {} : { registryId: x.registryId })` and a line that hands
//   the id on (`rootOf(row.registryId)`): those use its value;
// - taint: a name bound on a line that has a finding, used anywhere else (an exported name in
//   every file, through `import { X as Y }`; any other in its own file).
// - content: host content read from the host's own folders (`new URL("./roles/", …)`).
// Rust's rules are `rust.mjs`'s.

export const SOURCE_LITERALS = ["bundled", "registry", "dev", "local"];
export const RESERVED = ["finisher", "fin", "official", "system", "local"];

const LIT = SOURCE_LITERALS.join("|");
/** What a stand-in field holds when the source fixed it: a developer plugin's `treeHash`, the app's asker. */
const FIXED = "bundled|registry|dev|system";
const SRC = String.raw`(?:\??\.\s*source|\[\s*["']source["']\s*\]|\bsource)(?:\??\.kind)?(?![\w$])`;
const Q = String.raw`["'\x60]`;
const P1 = [new RegExp(String.raw`${SRC}\s*[!=]==?\s*${Q}(?:${LIT})${Q}`), new RegExp(String.raw`${Q}(?:${LIT})${Q}\s*[!=]==?\s*[\w$?.\]\)]*${SRC}`)];
const SWITCH = new RegExp(String.raw`\bswitch\s*\(\s*[\w$?.\[\]"']*${SRC}\s*\)`);
const CASE = new RegExp(String.raw`\bcase\s+${Q}(?:${LIT})${Q}\s*:`);
const P3 = [/\??\.\s*bundled\b(?!\s*:)/, /\bbundled\s*\?\.\s*\(/];
const P4 = [/\bis_reserved\s*\(/, /\bis_dev\s*\(/, /\bis_local(?:_pack)?\s*\(/, /\bRESERVED_PUBLISHERS\b/, /\bDEV_PUBLISHER\b/, /\bLOCAL_PUBLISHER\b/, /startsWith\(\s*["'\x60]@?(?:dev|local)\//, /["'\x60]@(?:dev|local)\/["'\x60]/, /\.publisher\(\)\s*[!=]==?\s*["'\x60]/, /["'\x60][^"'\x60]*["'\x60]\s*[!=]==?\s*[\w$?.]*\.publisher\(\)/];
const P5 = new RegExp(String.raw`(["'\x60])(@(?:${RESERVED.join("|")})\/[a-z0-9][a-z0-9._-]*)(?::[\w.-]+)?\1`, "g");
const P6 = /\bBUNDLED_PLUGINS\b/;
/** A `source` member read; S1 when it decides (the decision forms below). */
const MEMBER = String.raw`(?:\??\.\s*source|\[\s*["']source["']\s*\])(?:\??\.kind)?(?![\w$])`;
const S1 = [
  new RegExp(String.raw`${MEMBER}\s*(?:[!=]==?|\?(?!\.)|&&|\|\|)`),
  new RegExp(String.raw`(?:[!=]==?|&&|\|\|)\s*[\w$?.\]\)]*${MEMBER}`),
  // A negation, not TypeScript's non-null `x!.source` (an `!` right after a name or a bracket).
  new RegExp(String.raw`(?<![\w$\])\]])!\s*[\w$?.]*${MEMBER}`),
  new RegExp(String.raw`\bif\s*\(\s*[\w$?.]*${MEMBER}\s*\)`),
  new RegExp(String.raw`\[\s*[\w$?.]+${MEMBER}\s*\]`),
  new RegExp(String.raw`\bswitch\s*\(\s*[\w$?.]*${MEMBER}\s*\)`),
];
const S2 = [/\{([^{}]*)\}\s*=(?![=>])/, /\(\s*\{([^{}]*)\}\s*(?::[^)]*)?\)\s*=>/];
const S2_NAME = /(?:^|[,{\s])(?:source|bundled)\s*(?:[:,=}]|$)/;
const S3 = [new RegExp(String.raw`\.(?:includes|has)\(\s*[\w$?.\[\]"']*${MEMBER}\s*\)`), /\b[\w$]*(?:[bB]undled|BUNDLED|[sS]ource|SOURCE)[\w$]*\s*\??\.(?:includes|has)\(/];
const STAND_IN = [
  new RegExp(String.raw`\b(?:treeHash|installedBy|byKind|byId)\s*[!=]==?\s*(?:${Q}(?:${FIXED})${Q}|[A-Z][A-Z0-9_]*\b)`),
  new RegExp(String.raw`(?:${Q}(?:${FIXED})${Q}|\b[A-Z][A-Z0-9_]*)\s*[!=]==?\s*[\w$?.]*\b(?:treeHash|installedBy|byKind|byId)\b`),
];
const REGISTRY_ID = /registryId\s*[!=]==?\s*(?:undefined|null)\b|\b(?:undefined|null)\s*[!=]==?\s*[\w$?.]*registryId\b/g;
const COPY_THROUGH = /\.\.\.\(\s*((?:[\w$?.]+\.)?)registryId\s*[!=]==?\s*(?:undefined|null)\s*\?\s*\{\s*\}\s*:\s*\{\s*registryId(?:\s*:\s*\1registryId)?\s*\}\s*\)/g;
/** A line that hands the id on (a lookup by it, an argument) uses its value: a presence test there guards that use. */
const ID_USED = /[(,]\s*[\w$?.]*registryId!?\s*[,)]/;
const BINDING = [/^\s*(export\s+)?(?:declare\s+)?(?:const|let|var)\s+([\w$]+)/, /^\s*(?:(?:private|public|protected|readonly|static)\s+)+([\w$#]+)\s*(?::[^=]*)?=(?![=>])/];
const IMPORT_LINE = /^\s*(?:import\b|export\s*\{[^}]*\}\s*from\b)/;

/** Whether `line` holds a plugin-id literal (P5): a reserved publisher's, or a bundled plugin's in either spelling. */
export function namesPluginId(line, ctx) {
  for (const m of line.matchAll(P5)) if (!ctx.packages.has(m[2])) return true;
  return ctx.bundledIds.some((id) => new RegExp(String.raw`["'\x60]${id.replace(/[.]/g, "\\.")}(?::[\w.-]+)?["'\x60]`).test(line));
}

/** Host content read from the host's own folders (`new URL("./roles/", …)`), which P0b moves into packs. */
const CONTENT = /\bnew\s+URL\(\s*["'\x60]\.\/[\w-]+\/["'\x60]/;

/** Which rule `line` breaks, if any (taint is decided afterwards, from the bindings). */
export function lineRule(line, ctx) {
  if (P1.some((r) => r.test(line))) return "P1";
  if (SWITCH.test(line) && ctx.switchCases()) return "P1";
  if (P3.some((r) => r.test(line))) return "P3";
  if (P4.some((r) => r.test(line))) return "P4";
  if (namesPluginId(line, ctx)) return "P5";
  if (P6.test(line)) return "P6";
  if (ctx.pluginCode) {
    if (S1.some((r) => r.test(line))) return "S1";
    if (S2.some((r) => S2_NAME.test(r.exec(line)?.[1] ?? ""))) return "S2";
    if (S3.some((r) => r.test(line))) return "S3";
  }
  if (STAND_IN.some((r) => r.test(line))) return "standIn";
  if (CONTENT.test(line)) return "content";
  const presence = [...line.matchAll(REGISTRY_ID)].length;
  if (presence > [...line.matchAll(COPY_THROUGH)].length && !ID_USED.test(line)) return "standIn";
  return undefined;
}

/** The findings of one file's stripped `text`, before taint: `[{ line, rule, text }]`. */
export function fileFindings(text, ctx) {
  const lines = text.split("\n");
  const out = [];
  lines.forEach((line, i) => {
    const switchCases = () => {
      // The `switch`'s own block: the lines up to the brace that closes the one it opens.
      let depth = 0;
      for (let j = i; j < lines.length; j++) {
        if (j > i && CASE.test(lines[j]) && depth === 1) return true;
        for (const c of lines[j]) depth += c === "{" ? 1 : c === "}" ? -1 : 0;
        if (j > i && depth <= 0) return false;
      }
      return false;
    };
    const rule = lineRule(line, { ...ctx, switchCases });
    if (rule !== undefined) out.push({ line: i + 1, rule, text: line.trim() });
  });
  return out;
}

/** The name `line` binds, and whether it is exported. */
export function bindingOf(line) {
  for (const r of BINDING) {
    const m = r.exec(line);
    if (m) return m.length === 3 ? { name: m[2], exported: m[1] !== undefined } : { name: m[1], exported: false };
  }
  return undefined;
}

/** `import { A as B }` pairs on `line` (`A` alone for `import { A }`). */
export function importsOf(line) {
  const m = /\{([^}]*)\}/.exec(line);
  if (!IMPORT_LINE.test(line) || !m) return [];
  return m[1].split(",").map((s) => s.trim().replace(/^type\s+/, "")).filter(Boolean).map((s) => {
    const [from, as] = s.split(/\s+as\s+/);
    return { from, as: as ?? from };
  });
}

/** Whether `line` names `name` other than by importing it. */
export function uses(line, name) {
  return !IMPORT_LINE.test(line) && new RegExp(String.raw`(?<![\w$.])${name.replace(/[$#]/g, "\\$&")}(?![\w$])`).test(line);
}
