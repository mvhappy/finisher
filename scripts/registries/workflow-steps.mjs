// Mirror emitter & verifier (plan 8L Task 12, Decision 10): verifies the explicit, audited
// `KERNEL_STEPS` allow-list and `KERNEL_STEP_OUTPUTS` in
// `crates/fin-plugin-api/src/workflow/steps.rs` against `packages/contracts/registry.json` and
// live `FinRpcs` result schemas from `@finisher/contracts`, and mirrors the verified
// `(command, rpc)` pairs into `crates/fin-plugin-api/src/workflow/steps_gen.rs`.
//
// Invariants enforced:
// 1. Explicit allow-list validity: `KERNEL_STEPS` is sorted, deduplicated, and every row exists
//    in `registry.json`, is non-dynamic, non-composable, takes no path arguments, is not a file
//    command (`plugin.file.*`), and maps to exactly one non-`tx.commit` server RPC.
// 2. Output schema fidelity: every declared `(name, kind, pointer)` in `KERNEL_STEP_OUTPUTS`
//    belongs to an allow-listed step and resolves, through `type: "object"` nodes that list each
//    segment in `required`, to a string (or nullable string) in EVERY variant (`anyOf`, `oneOf`,
//    `allOf`, `type` arrays) of that step's single RPC result schema.
// Static imports are `node:` only (`gen-registries.mjs` enforces it).
import { existsSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

export const name = "workflow-steps";
const REGISTRY = "packages/contracts/registry.json";
const CONTRACTS_BARREL = "packages/contracts/src/index.ts";
const CONTRACTS_PKG = "packages/contracts/package.json";
const STEPS_RS = "crates/fin-plugin-api/src/workflow/steps.rs";
const OUT = "crates/fin-plugin-api/src/workflow/steps_gen.rs";

export const inputs = ["packages/contracts", STEPS_RS];

const byText = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

function hasPathArg(cmd) {
  return Object.values(cmd.argKinds ?? {}).includes("path");
}

function isFileCommand(cmd) {
  return (cmd.rpcs ?? []).some((r) => typeof r?.method === "string" && r.method.startsWith("plugin.file."));
}

/** Strips `//` line comments outside string literals. */
function stripLineComments(text) {
  let out = "";
  let inStr = false;
  let esc = false;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (inStr) {
      out += ch;
      if (esc) esc = false;
      else if (ch === "\\") esc = true;
      else if (ch === '"') inStr = false;
      continue;
    }
    if (ch === '"') {
      inStr = true;
      out += ch;
      continue;
    }
    if (ch === "/" && text[i + 1] === "/") {
      while (i < text.length && text[i] !== "\n") i++;
      if (i < text.length) out += "\n";
      continue;
    }
    out += ch;
  }
  return out;
}

/** Extracts the inner body of `pub const <constName>: ... = &[ ... ];` by balanced brackets. */
function extractSliceBody(source, constName) {
  const decl = `pub const ${constName}`;
  const start = source.indexOf(decl);
  if (start === -1) throw new Error(`${STEPS_RS}: missing \`${decl}\``);
  const eq = source.indexOf("=", start);
  if (eq === -1) throw new Error(`${STEPS_RS}: missing \`=\` for \`${constName}\``);
  const open = source.indexOf("&[", eq);
  if (open === -1) throw new Error(`${STEPS_RS}: missing \`&[\` for \`${constName}\``);
  let depth = 0;
  let inStr = false;
  let esc = false;
  for (let i = open + 1; i < source.length; i++) {
    const ch = source[i];
    if (inStr) {
      if (esc) esc = false;
      else if (ch === "\\") esc = true;
      else if (ch === '"') inStr = false;
      continue;
    }
    if (ch === '"') {
      inStr = true;
      continue;
    }
    if (ch === "/" && source[i + 1] === "/") {
      while (i < source.length && source[i] !== "\n") i++;
      continue;
    }
    if (ch === "[") depth++;
    else if (ch === "]") {
      depth--;
      if (depth === 0) {
        if (source[i + 1] !== ";") {
          throw new Error(`${STEPS_RS}: expected \`;\` after \`${constName}\` slice`);
        }
        return source.slice(open + 2, i);
      }
    }
  }
  throw new Error(`${STEPS_RS}: unterminated \`${constName}\``);
}

/** Splits comma-separated top-level items respecting `()`, `[]`, `{}` and strings. */
function splitTopLevelItems(body, label) {
  const clean = stripLineComments(body);
  const items = [];
  let depthParen = 0;
  let depthBracket = 0;
  let depthBrace = 0;
  let inStr = false;
  let esc = false;
  let itemStart = 0;

  for (let i = 0; i < clean.length; i++) {
    const ch = clean[i];
    if (inStr) {
      if (esc) esc = false;
      else if (ch === "\\") esc = true;
      else if (ch === '"') inStr = false;
      continue;
    }
    if (ch === '"') {
      inStr = true;
      continue;
    }
    if (ch === "(") depthParen++;
    else if (ch === ")") depthParen--;
    else if (ch === "[") depthBracket++;
    else if (ch === "]") depthBracket--;
    else if (ch === "{") depthBrace++;
    else if (ch === "}") depthBrace--;
    if (depthParen < 0 || depthBracket < 0 || depthBrace < 0) {
      throw new Error(`${STEPS_RS}: unbalanced delimiters in ${label}`);
    }
    if (ch === "," && depthParen === 0 && depthBracket === 0 && depthBrace === 0) {
      const piece = clean.slice(itemStart, i).trim();
      if (!piece) throw new Error(`${STEPS_RS}: empty entry in ${label}`);
      items.push(piece);
      itemStart = i + 1;
    }
  }
  if (inStr || depthParen !== 0 || depthBracket !== 0 || depthBrace !== 0) {
    throw new Error(`${STEPS_RS}: unterminated construct in ${label}`);
  }
  const tail = clean.slice(itemStart).trim();
  if (tail) items.push(tail);
  return items;
}

const STEP_CMD_RE = /^[a-z][a-z0-9.-]*$/;
const OUTPUT_ITEM_RE =
  /^KernelStepOutput\s*\{\s*name:\s*"([a-z][a-zA-Z0-9_-]{0,63})"\s*,\s*kind:\s*OutputIdKind::(Branch|Item|Asset|Job)\s*,\s*pointer:\s*"([^"]*)"\s*,?\s*\}$/;

/** Strictly parses `pub const KERNEL_STEPS` from `steps.rs`; fails on any unreadable item. */
export function extractKernelSteps(source) {
  const body = extractSliceBody(source, "KERNEL_STEPS");
  const items = splitTopLevelItems(body, "KERNEL_STEPS");
  const out = [];
  for (const item of items) {
    const m = item.match(/^"([^"]+)"$/);
    if (!m || !STEP_CMD_RE.test(m[1])) {
      throw new Error(`${STEPS_RS}: cannot parse KERNEL_STEPS entry ${JSON.stringify(item)}`);
    }
    out.push(m[1]);
  }
  return out;
}

/**
 * Strictly parses every `(command, &[KernelStepOutput { ... }])` entry from `KERNEL_STEP_OUTPUTS`
 * in `steps.rs`. Throws on any tuple or output entry it cannot parse (never silently drops one).
 */
export function extractStepOutputs(source) {
  const body = extractSliceBody(source, "KERNEL_STEP_OUTPUTS");
  const tuples = splitTopLevelItems(body, "KERNEL_STEP_OUTPUTS");
  const entries = [];
  for (const tuple of tuples) {
    const m = tuple.match(/^\(\s*"([^"]*)"\s*,\s*&\[([\s\S]*)\]\s*,?\s*\)$/);
    if (!m) {
      throw new Error(`${STEPS_RS}: cannot parse KERNEL_STEP_OUTPUTS entry: ${tuple}`);
    }
    const [, command, inner] = m;
    if (!STEP_CMD_RE.test(command)) {
      throw new Error(`${STEPS_RS}: invalid kernel step command name ${JSON.stringify(command)} in KERNEL_STEP_OUTPUTS`);
    }
    const outItems = splitTopLevelItems(inner, `KERNEL_STEP_OUTPUTS[${command}]`);
    if (outItems.length === 0) {
      throw new Error(`${STEPS_RS}: empty outputs list for ${JSON.stringify(command)} in KERNEL_STEP_OUTPUTS`);
    }
    const outputs = [];
    for (const rawOut of outItems) {
      const om = rawOut.match(OUTPUT_ITEM_RE);
      if (!om) {
        throw new Error(`${STEPS_RS}: cannot parse KernelStepOutput for ${JSON.stringify(command)}: ${rawOut}`);
      }
      outputs.push({ name: om[1], kind: om[2], pointer: om[3] });
    }
    entries.push({ command, outputs });
  }
  return entries;
}

/** Extracts the command names from `pub const KERNEL_STEP_OUTPUTS` in `steps.rs` (fails on malformed tuples). */
export function extractStepNames(source) {
  return extractStepOutputs(source).map((e) => e.command);
}

/** RFC 6901 JSON pointer check (`""` or `/...` with valid `~0`/`~1` escapes). */
export function isJsonPointer(p) {
  if (p === "") return true;
  if (!p.startsWith("/")) return false;
  for (let i = 1; i < p.length; i++) {
    if (p[i] === "~") {
      if (p[i + 1] !== "0" && p[i + 1] !== "1") return false;
      i++;
    }
  }
  return true;
}

function unescapePointerToken(tok) {
  return tok.replaceAll("~1", "/").replaceAll("~0", "~");
}

function deref(doc, node) {
  let cur = node;
  const seen = new Set();
  while (cur && typeof cur.$ref === "string") {
    if (seen.has(cur.$ref)) break;
    seen.add(cur.$ref);
    const key = cur.$ref.replace(/^#\/(?:\$defs|definitions)\//, "");
    cur = doc.definitions?.[key] ?? doc.$defs?.[key];
  }
  return cur;
}

function isNullOnly(doc, node, seen = new Set()) {
  const n = deref(doc, node);
  if (!n || typeof n !== "object" || seen.has(n)) return false;
  if (n.type === "null" || n.const === null) return true;
  if (Array.isArray(n.type) && n.type.length > 0 && n.type.every((t) => t === "null")) return true;
  if (Array.isArray(n.enum) && n.enum.length > 0 && n.enum.every((v) => v === null)) return true;
  return false;
}

function typeAllowsOnlyStringOrNull(type) {
  if (typeof type === "string") return type === "string";
  if (Array.isArray(type)) {
    return type.length > 0 && type.includes("string") && type.every((t) => t === "string" || t === "null");
  }
  return false;
}

function isStringLeaf(doc, node, seen = new Set()) {
  const n = deref(doc, node);
  if (!n || typeof n !== "object" || seen.has(n)) return false;
  const nextSeen = new Set(seen);
  nextSeen.add(n);

  const hasAny = Array.isArray(n.anyOf);
  const hasOne = Array.isArray(n.oneOf);
  const hasAll = Array.isArray(n.allOf);
  if (hasAny || hasOne || hasAll) {
    for (const branches of [hasAny ? n.anyOf : null, hasOne ? n.oneOf : null].filter(Boolean)) {
      if (branches.length === 0) return false;
      let hasString = false;
      for (const b of branches) {
        if (isStringLeaf(doc, b, nextSeen)) hasString = true;
        else if (!isNullOnly(doc, b, nextSeen)) return false;
      }
      if (!hasString) return false;
    }
    if (hasAll) {
      if (n.allOf.length === 0) return false;
      for (const b of n.allOf) {
        if (!isStringLeaf(doc, b, nextSeen)) return false;
      }
    }
    if (n.type !== undefined && !typeAllowsOnlyStringOrNull(n.type)) return false;
    if (n.enum !== undefined) {
      if (
        !Array.isArray(n.enum) ||
        n.enum.length === 0 ||
        !n.enum.some((v) => typeof v === "string") ||
        !n.enum.every((v) => typeof v === "string" || v === null)
      ) {
        return false;
      }
    }
    if ("const" in n && typeof n.const !== "string") return false;
    return true;
  }

  if ("const" in n) {
    if (typeof n.const !== "string") return false;
    if (n.type !== undefined && !typeAllowsOnlyStringOrNull(n.type)) return false;
    return true;
  }
  if (Array.isArray(n.enum)) {
    return (
      n.enum.length > 0 &&
      n.enum.some((v) => typeof v === "string") &&
      n.enum.every((v) => typeof v === "string" || v === null)
    );
  }
  if (n.type !== undefined) return typeAllowsOnlyStringOrNull(n.type);
  return false;
}

function isObjectType(type) {
  if (typeof type === "string") return type === "object";
  return Array.isArray(type) && type.length > 0 && type.every((t) => t === "object");
}

/**
 * Returns true iff `pointer` is always present and a string (or nullable string) in every
 * variant (`anyOf`, `oneOf`, `allOf`, `type` arrays) of JSON Schema `doc`: every node the walk
 * passes through is `type: "object"` (a combinator node's branches each are), names the next
 * segment in `properties` AND in `required` (an optional key can be absent from a success), and
 * every leaf variant is a string or `null` with at least one string.
 */
export function schemaPointerIsString(doc, pointer) {
  if (!doc || !doc.schema || !isJsonPointer(pointer)) return false;
  const tokens = pointer === "" ? [] : pointer.slice(1).split("/").map(unescapePointerToken);
  const walk = (node, idx, seen) => {
    const n = deref(doc, node);
    if (!n || typeof n !== "object" || seen.has(n)) return false;
    if (idx === tokens.length) return isStringLeaf(doc, n, seen);
    const nextSeen = new Set(seen);
    nextSeen.add(n);
    const combinators = [n.anyOf, n.oneOf, n.allOf].filter((c) => c !== undefined);
    if (combinators.length > 0) {
      if (n.type !== undefined && !isObjectType(n.type)) return false;
      return combinators.every(
        (branches) =>
          Array.isArray(branches) &&
          branches.length > 0 &&
          branches.every((b) => walk(b, idx, nextSeen)),
      );
    }
    if (!isObjectType(n.type)) return false;
    const tok = tokens[idx];
    if (!n.properties || typeof n.properties !== "object" || !Object.prototype.hasOwnProperty.call(n.properties, tok)) {
      return false;
    }
    if (!Array.isArray(n.required) || !n.required.includes(tok)) return false;
    return walk(n.properties[tok], idx + 1, nextSeen);
  };
  return walk(doc.schema, 0, new Set());
}

/**
 * Verifies every command in the explicit `allowList` exists in `registry`, is server-side with a
 * single non-`tx.commit` RPC, is not dynamic/composable/file-command, and takes no path arguments.
 * Returns sorted `[{ command, rpc }]` pairs.
 */
export function checkKernelSteps(allowList, registry, rpcSchemas = null) {
  if (!Array.isArray(allowList) || allowList.length === 0) {
    throw new Error("KERNEL_STEPS allow-list must be non-empty");
  }
  const seen = new Set();
  for (let i = 0; i < allowList.length; i++) {
    const cmd = allowList[i];
    if (seen.has(cmd)) {
      throw new Error(`duplicate kernel step ${JSON.stringify(cmd)} in KERNEL_STEPS`);
    }
    seen.add(cmd);
    if (i > 0 && byText(allowList[i - 1], cmd) > 0) {
      throw new Error(`KERNEL_STEPS must be sorted (${JSON.stringify(allowList[i - 1])} > ${JSON.stringify(cmd)})`);
    }
  }
  const byId = new Map((registry.commands ?? []).map((c) => [c.id ?? c.name, c]));
  const pairs = [];
  for (const cmd of allowList) {
    const row = byId.get(cmd);
    if (!row) {
      throw new Error(`workflow step ${JSON.stringify(cmd)} is not in ${REGISTRY}`);
    }
    if (row.dynamic) {
      throw new Error(`workflow step ${JSON.stringify(cmd)} is a dynamic registry entry, not a kernel step`);
    }
    if (isFileCommand(row)) {
      throw new Error(`workflow step ${JSON.stringify(cmd)} is a file command and cannot be a workflow step`);
    }
    if (hasPathArg(row)) {
      throw new Error(`workflow step ${JSON.stringify(cmd)} takes a client-side path argument and cannot be a workflow step`);
    }
    if (row.composable === true) {
      throw new Error(`workflow step ${JSON.stringify(cmd)} is a composable tx.commit builder and cannot be a kernel step`);
    }
    const rpcs = (row.rpcs ?? []).map((r) => r?.method).filter((m) => typeof m === "string" && m.length > 0);
    if (rpcs.length === 0) {
      throw new Error(`workflow step ${JSON.stringify(cmd)} is client-only (no server RPC) and cannot be a workflow step`);
    }
    if (rpcs.length !== 1) {
      throw new Error(
        `workflow step ${JSON.stringify(cmd)} maps to ${rpcs.length} RPCs (${JSON.stringify(rpcs)}); a kernel step must have a single RPC`,
      );
    }
    const method = rpcs[0];
    if (method === "tx.commit") {
      throw new Error(`workflow step ${JSON.stringify(cmd)} is a client-side tx.commit builder and cannot be a kernel step`);
    }
    if (rpcSchemas && !rpcSchemas.has(method)) {
      throw new Error(`no RPC result schema found for ${JSON.stringify(method)} (step ${JSON.stringify(cmd)})`);
    }
    pairs.push({ command: cmd, rpc: method });
  }
  return pairs;
}

/**
 * Verifies every declared kernel step output `(command, name, kind, pointer)` against both
 * `allowList` (single-RPC server-only allow-list) and `rpcSchemas` (the RPC's result schema).
 */
export function checkStepOutputs(entries, allowList, registry, rpcSchemas) {
  const pairs = checkKernelSteps(allowList, registry, rpcSchemas);
  const rpcByCmd = new Map(pairs.map((p) => [p.command, p.rpc]));
  const seenCmds = new Set();
  for (const { command, outputs } of entries) {
    if (seenCmds.has(command)) {
      throw new Error(`duplicate kernel step ${JSON.stringify(command)} in KERNEL_STEP_OUTPUTS`);
    }
    seenCmds.add(command);
    const method = rpcByCmd.get(command);
    if (!method) {
      throw new Error(`KERNEL_STEP_OUTPUTS entry ${JSON.stringify(command)} is not in KERNEL_STEPS`);
    }
    const doc = rpcSchemas.get(method);
    if (!doc) {
      throw new Error(`no RPC result schema found for ${JSON.stringify(method)} (step ${JSON.stringify(command)})`);
    }
    const seenOut = new Set();
    for (const out of outputs) {
      if (seenOut.has(out.name)) {
        throw new Error(`duplicate output ${JSON.stringify(out.name)} on kernel step ${JSON.stringify(command)}`);
      }
      seenOut.add(out.name);
      if (!isJsonPointer(out.pointer)) {
        throw new Error(`invalid RFC 6901 pointer ${JSON.stringify(out.pointer)} on ${command}.${out.name}`);
      }
      if (!schemaPointerIsString(doc, out.pointer)) {
        throw new Error(
          `kernel step ${JSON.stringify(command)} output ${JSON.stringify(out.name)} (pointer ${JSON.stringify(out.pointer)}) does not resolve to a string id field in every variant of RPC ${JSON.stringify(method)}'s result schema`,
        );
      }
    }
  }
}

/** Builds a Map<rpcMethod, JsonSchemaDocument> from live `@finisher/contracts` `FinRpcs`. */
export async function loadRpcResultSchemas(root) {
  const barrel = join(root, CONTRACTS_BARREL);
  if (!existsSync(barrel)) throw new Error(`no ${CONTRACTS_BARREL} to read FinRpcs from`);
  const pkgPath = join(root, CONTRACTS_PKG);
  const req = createRequire(pkgPath);
  const effectEntry = req.resolve("effect");
  const [{ FinRpcs }, { Schema }] = await Promise.all([
    import(pathToFileURL(barrel).href),
    import(pathToFileURL(effectEntry).href),
  ]);
  const map = new Map();
  for (const rpc of FinRpcs.requests.values()) {
    map.set(rpc._tag, Schema.toJsonSchemaDocument(rpc.successSchema));
  }
  return map;
}

export function render(pairs) {
  const list = [
    "    // One (command, rpc) pair per line.",
    ...pairs.map(({ command, rpc }) => `    (${JSON.stringify(command)}, ${JSON.stringify(rpc)}),`),
  ];
  return [
    "// @generated by scripts/gen-registries.mjs (scripts/registries/workflow-steps.mjs) from",
    "// crates/fin-plugin-api/src/workflow/steps.rs and packages/contracts/registry.json.",
    "// Do not edit; run `pnpm regen`.",
    "",
    "/// Verified `(command, rpc)` pairs for every allow-listed kernel workflow step in",
    "/// [`super::KERNEL_STEPS`] (fc §3.9, plan 8L Decision 10). Sorted by command name for binary",
    "/// search.",
    "pub const KERNEL_STEP_RPCS: &[(&str, &str)] = &[",
    ...list,
    "];",
    "",
  ].join("\n");
}

export const files = [{ path: OUT, empty: render([]), stage: "mirror" }];

export async function outputs(root, stage) {
  if (stage !== "mirror") return [];
  const regPath = join(root, REGISTRY);
  if (!existsSync(regPath)) {
    throw new Error(`no ${REGISTRY} to mirror (stage 2 writes it: node scripts/check-registry.mjs --write)`);
  }
  const stepsPath = join(root, STEPS_RS);
  if (!existsSync(stepsPath)) {
    throw new Error(`no ${STEPS_RS} to validate kernel workflow steps against ${REGISTRY}`);
  }
  const registry = JSON.parse(readFileSync(regPath, "utf8"));
  const stepsSource = readFileSync(stepsPath, "utf8");
  const allowList = extractKernelSteps(stepsSource);
  const declared = extractStepOutputs(stepsSource);
  const rpcSchemas = await loadRpcResultSchemas(root);
  const pairs = checkKernelSteps(allowList, registry, rpcSchemas);
  checkStepOutputs(declared, allowList, registry, rpcSchemas);
  return [{ path: OUT, text: render(pairs) }];
}
