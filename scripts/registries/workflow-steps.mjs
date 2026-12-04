// Mirror emitter (plan 8L Task 12, Decision 10): mirrors the server-side rows of
// `packages/contracts/registry.json` into `crates/fin-plugin-api/src/workflow/steps_gen.rs` and
// enforces two invariants over `crates/fin-plugin-api/src/workflow/steps.rs`:
// 1. Where the work happens: a kernel step is a registry row whose work is entirely the server's
//    (non-dynamic, non-empty server RPC, no path arguments, not a file command, not a client-side
//    `tx.commit` builder / `composable` command, and not in `CLIENT_LOCAL_COMMANDS`).
// 2. Output schema fidelity: every declared `(name, kind, pointer)` in `KERNEL_STEP_OUTPUTS`
//    resolves to a string (or nullable string) field in every server RPC result schema of that
//    command (checked against live `FinRpcs` from `@finisher/contracts`).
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

/** Client-local commands mirrored from `CLIENT_LOCAL_COMMANDS` in `steps.rs` (checked equal). */
export const CLIENT_LOCAL_COMMANDS = new Set([
  "asset.refresh",
  "context",
  "plugin.install",
  "status",
  "try",
  "try.drop",
  "try.keep",
]);

const byText = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

function hasPathArg(cmd) {
  return Object.values(cmd.argKinds ?? {}).includes("path");
}

function isFileCommand(cmd) {
  return (cmd.rpcs ?? []).some((r) => typeof r?.method === "string" && r.method.startsWith("plugin.file."));
}

function serverRpcMethods(cmd) {
  const methods = (cmd.rpcs ?? [])
    .map((r) => r?.method)
    .filter((m) => typeof m === "string" && m.length > 0 && m !== "tx.commit");
  return [...new Set(methods)];
}

function isTxCommitBuilder(cmd) {
  if (cmd.composable === true) return true;
  const rpcs = (cmd.rpcs ?? []).map((r) => r?.method).filter((m) => typeof m === "string");
  return rpcs.length > 0 && rpcs.every((m) => m === "tx.commit");
}

/** Sorted ids of every server-side row of `registry` eligible to run as a workflow kernel step. */
export function serverSideCommands(registry, clientLocal = CLIENT_LOCAL_COMMANDS) {
  const ids = [];
  for (const c of registry.commands ?? []) {
    const id = c.id ?? c.name;
    if (!id || c.dynamic) continue;
    if (!Array.isArray(c.rpcs) || c.rpcs.length === 0) continue;
    if (hasPathArg(c)) continue;
    if (isFileCommand(c)) continue;
    if (isTxCommitBuilder(c)) continue;
    if (clientLocal.has(id)) continue;
    ids.push(id);
  }
  return [...new Set(ids)].sort(byText);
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

/** Strictly parses `pub const CLIENT_LOCAL_COMMANDS` from `steps.rs`; fails on any unreadable item. */
export function extractClientLocalCommands(source) {
  const body = extractSliceBody(source, "CLIENT_LOCAL_COMMANDS");
  const items = splitTopLevelItems(body, "CLIENT_LOCAL_COMMANDS");
  const out = [];
  for (const item of items) {
    const m = item.match(/^"([^"]+)"$/);
    if (!m || !STEP_CMD_RE.test(m[1])) {
      throw new Error(`${STEPS_RS}: cannot parse CLIENT_LOCAL_COMMANDS entry ${JSON.stringify(item)}`);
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

function isStringLeaf(doc, node) {
  const n = deref(doc, node);
  if (!n || typeof n !== "object") return false;
  if (n.type === "string" || typeof n.const === "string") return true;
  if (Array.isArray(n.type) && n.type.includes("string")) return true;
  if (Array.isArray(n.enum) && n.enum.every((v) => typeof v === "string")) return true;
  const branches = n.anyOf ?? n.oneOf;
  if (Array.isArray(branches) && branches.length > 0) {
    // Nullable string (`string | null`) or string union: at least one branch is string, others only null/string.
    let hasString = false;
    for (const b of branches) {
      const rb = deref(doc, b);
      if (isStringLeaf(doc, rb)) hasString = true;
      else if (rb?.type !== "null" && rb?.const !== null) return false;
    }
    return hasString;
  }
  return false;
}

/** Returns true iff `pointer` resolves to a string (or nullable string) field in JSON Schema `doc`. */
export function schemaPointerIsString(doc, pointer) {
  if (!doc || !doc.schema || !isJsonPointer(pointer)) return false;
  const tokens = pointer === "" ? [] : pointer.slice(1).split("/").map(unescapePointerToken);
  const walk = (node, idx) => {
    const n = deref(doc, node);
    if (!n || typeof n !== "object") return false;
    if (idx === tokens.length) return isStringLeaf(doc, n);
    const branches = n.anyOf ?? n.oneOf;
    if (Array.isArray(branches)) {
      return branches.some((b) => walk(b, idx));
    }
    const tok = tokens[idx];
    if (n.properties && Object.prototype.hasOwnProperty.call(n.properties, tok)) {
      return walk(n.properties[tok], idx + 1);
    }
    return false;
  };
  return walk(doc.schema, 0);
}

/** Verifies every step in `stepNames` is in `allowed` (and explains why when it is not). */
export function checkStepTable(stepNames, allowed, registry, clientLocal = CLIENT_LOCAL_COMMANDS) {
  const allowedSet = new Set(allowed);
  const byId = new Map((registry.commands ?? []).map((c) => [c.id ?? c.name, c]));
  for (const cmd of stepNames) {
    if (allowedSet.has(cmd)) continue;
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
    if (!Array.isArray(row.rpcs) || row.rpcs.length === 0) {
      throw new Error(`workflow step ${JSON.stringify(cmd)} is client-only (no server RPC) and cannot be a workflow step`);
    }
    if (isTxCommitBuilder(row)) {
      throw new Error(`workflow step ${JSON.stringify(cmd)} is a client-side tx.commit builder and cannot be a kernel step`);
    }
    if (clientLocal.has(cmd)) {
      throw new Error(`workflow step ${JSON.stringify(cmd)} has client-local effects and cannot be a kernel step`);
    }
    throw new Error(`workflow step ${JSON.stringify(cmd)} is not an eligible server-side step`);
  }
}

/**
 * Verifies every declared kernel step output `(command, name, kind, pointer)` against both
 * `allowed` (server-only criterion) and `rpcSchemas` (the RPC's actual result schema).
 */
export function checkStepOutputs(entries, allowed, registry, rpcSchemas, clientLocal = CLIENT_LOCAL_COMMANDS) {
  checkStepTable(
    entries.map((e) => e.command),
    allowed,
    registry,
    clientLocal,
  );
  const byId = new Map((registry.commands ?? []).map((c) => [c.id ?? c.name, c]));
  const seenCmds = new Set();
  for (const { command, outputs } of entries) {
    if (seenCmds.has(command)) {
      throw new Error(`duplicate kernel step ${JSON.stringify(command)} in KERNEL_STEP_OUTPUTS`);
    }
    seenCmds.add(command);
    const row = byId.get(command);
    const methods = serverRpcMethods(row);
    if (methods.length === 0) {
      throw new Error(`kernel step ${JSON.stringify(command)} has no non-tx.commit server RPC`);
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
      for (const method of methods) {
        const doc = rpcSchemas.get(method);
        if (!doc) {
          throw new Error(`no RPC result schema found for ${JSON.stringify(method)} (step ${JSON.stringify(command)})`);
        }
        if (!schemaPointerIsString(doc, out.pointer)) {
          throw new Error(
            `kernel step ${JSON.stringify(command)} output ${JSON.stringify(out.name)} (pointer ${JSON.stringify(out.pointer)}) does not resolve to a string id field in RPC ${JSON.stringify(method)}'s result schema`,
          );
        }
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

export function render(commands) {
  const list = ["    // One command per line.", ...commands.map((c) => `    ${JSON.stringify(c)},`)];
  return [
    "// @generated by scripts/gen-registries.mjs (scripts/registries/workflow-steps.mjs) from",
    "// packages/contracts/registry.json. Do not edit; run `pnpm regen`.",
    "",
    "/// Server-side `fin` registry command ids allowed as workflow steps (fc §3.9, plan 8L",
    "/// Decision 10): non-dynamic rows whose work is entirely the server's (at least one",
    "/// non-`tx.commit` server RPC, not `composable`, no path arguments, no `plugin.file.*` file",
    "/// commands, and no client-local effects). Sorted for binary search.",
    "pub const SERVER_REGISTRY_COMMANDS: &[&str] = &[",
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
  const rustClientLocal = extractClientLocalCommands(stepsSource);
  const expectedClientLocal = [...CLIENT_LOCAL_COMMANDS].sort(byText);
  if (JSON.stringify([...rustClientLocal].sort(byText)) !== JSON.stringify(expectedClientLocal)) {
    throw new Error(
      `CLIENT_LOCAL_COMMANDS in ${STEPS_RS} (${JSON.stringify(rustClientLocal)}) drifted from workflow-steps.mjs (${JSON.stringify(expectedClientLocal)})`,
    );
  }
  const regIds = new Set((registry.commands ?? []).map((c) => c.id ?? c.name));
  for (const cmd of rustClientLocal) {
    if (!regIds.has(cmd)) {
      throw new Error(`CLIENT_LOCAL_COMMANDS entry ${JSON.stringify(cmd)} is not in ${REGISTRY}`);
    }
  }
  const allowed = serverSideCommands(registry, new Set(rustClientLocal));
  const declared = extractStepOutputs(stepsSource);
  const rpcSchemas = await loadRpcResultSchemas(root);
  checkStepOutputs(declared, allowed, registry, rpcSchemas, new Set(rustClientLocal));
  return [{ path: OUT, text: render(allowed) }];
}
