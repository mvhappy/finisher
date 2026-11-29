// Where S1–S3 apply: plugin-row code (P0 Decided here 9). A line scan cannot tell a plugin row's
// `source` from the many other `source` fields host code reads (review items, agent rules, media
// frames), and there is no type-aware TypeScript API to ask (TypeScript 7 is the Go compiler, and
// the gate takes no new dependency). So a file is plugin-row code when it lives under a `plugins/`
// or `analysis/` folder or is named `plugin…`, or it imports a plugin-row type (from the contracts,
// core-types, fin-node or finisherd's `plugins/tables.ts`; importing another module of `plugins/`,
// say a constant, does not hand it a row). The row types are derived, not listed: every
// declaration in the contracts, core-types, fin-node type sources and `plugins/tables.ts` whose body names the plugin source vocabulary
// (`PluginSourceSchema`, `PluginSourceName`, `SourceKind`, the literal union), then every one that
// names one of those, to a fixpoint.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

/** The type sources rows are declared in, and the vocabulary that marks a row. */
export const TYPE_SOURCES = ["packages/contracts/src/plugins.ts", "packages/core-types/src/generated/index.ts", "apps/finisherd/src/plugins/tables.ts"];
const VOCABULARY = /\bPluginSourceSchema\b|\bPluginSourceName\b|\bSourceKind\b|"bundled"\s*\|\s*"registry"\s*\|\s*"dev"/;
const DECLARATION = /^export\s+(?:declare\s+)?(?:interface|type|const|class)\s+([\w$]+)/;

/** Each exported declaration's name (a schema's without `Schema`) and body. */
export function declarations(text) {
  const out = [];
  let open = false;
  for (const line of text.split("\n")) {
    const m = DECLARATION.exec(line);
    if (m) {
      out.push({ name: m[1].replace(/Schema$/, ""), body: line });
      open = true;
    } else if (open && (/^\s/.test(line) || /^[})\]]/.test(line))) out[out.length - 1].body += `\n${line}`;
    else open = false;
  }
  return out;
}

/** The plugin-row type names declared in `texts` (an array of source texts). */
export function rowTypes(texts) {
  const decls = texts.flatMap(declarations);
  const rows = new Set(decls.filter((d) => VOCABULARY.test(d.body)).map((d) => d.name));
  for (let grew = true; grew; ) {
    grew = false;
    for (const d of decls) {
      if (rows.has(d.name)) continue;
      const body = d.body.replace(DECLARATION, "");
      if ([...rows].some((r) => new RegExp(String.raw`\b${r}(?:Schema)?\b`).test(body))) {
        rows.add(d.name);
        grew = true;
      }
    }
  }
  for (const v of ["PluginSource", "PluginSourceName", "SourceKind"]) rows.add(v);
  return rows;
}

/** The row types of the repository at `root` (the type sources and fin-node's `.d.ts` files). */
export function repoRowTypes(root, files) {
  const paths = [...TYPE_SOURCES, ...files.filter((p) => /^packages\/fin-node\/[^/]+\.d\.ts$/.test(p))];
  return rowTypes(paths.filter((p) => existsSync(join(root, p))).map((p) => readFileSync(join(root, p), "utf8")));
}

const PATH_RULE = (p) => /(?:^|\/)(?:plugins|analysis)\//.test(p) || /(?:^|\/)plugins?[^/]*$/.test(p);
const IMPORT = /\bimport\b[^;]*?\{([^}]*)\}[^;]*?\bfrom\s*["']([^"']+)["']/gs;
const ROW_MODULES = /^@finisher\/(?:contracts|core-types|fin-node)(?:\/|$)/;

/** Whether `path` (with `text`, comments stripped) is plugin-row code. */
export function isPluginCode(path, text, rows) {
  if (PATH_RULE(path)) return true;
  for (const m of text.matchAll(IMPORT)) {
    const from = m[2];
    if (!ROW_MODULES.test(from) && !/(?:^|\/)plugins\/tables(?:\.ts)?$/.test(from)) continue;
    const names = m[1].split(",").map((s) => s.trim().replace(/^type\s+/, "").split(/\s+as\s+/)[0]).filter(Boolean);
    if (names.some((n) => rows.has(n))) return true;
  }
  return false;
}
