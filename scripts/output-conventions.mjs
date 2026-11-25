// The output conventions (#571, owner 2026-11-24; agent spec §11.2): every output `fin`
// declares (`packages/contracts/fin-outputs.json`), and every RPC result `fin` relays
// (`packages/contracts/src/output-conventions.test.ts`), keeps five rules. Each finding names
// the output and the key:
//
// - OUTPUT_TIMESTAMP: a timestamp is integer milliseconds since the epoch under a key ending in
//   `At` (or a bare `at`); an object there is a timeline position (a `Rational`). In fin's own outputs it is a `UnixMs` (`format: "unix-ms"`), which
//   also refuses a value in seconds when a test runs the command; a `UnixMs` under any other
//   key, or a key naming another unit (`retryAtMs`), fails too.
// - OUTPUT_WARNING: a warning is `{code, message, details?, fix?}` (the error document's
//   shape), always in a list named `warnings`; a key named `warning` fails.
// - OUTPUT_UNION_TAG: a union of objects has a tag, a key every branch requires with a
//   distinct string literal (D39 readers tell an unknown member by it; a boolean cannot grow a
//   third value).
// - OUTPUT_KEY_TYPE: a key has one JSON type across all outputs (integer and number are one;
//   `null` and untyped values aside; a map's keys are data, not keys).
// - OUTPUT_SESSION_KEY: a session id is `session` (another's `<role>Session`), never `child`,
//   `childId` or `sessionId`.
//
// `exceptions` ([{rule, key, scope, reason}]) lists what may still break a rule, in fin's
// outputs (`scope: "fin"`) or the relayed RPC results (`"rpc"`); it only shrinks
// (`exceptionsAdded`, checked against the merge base by `check-registry.mjs`). An exception of
// the scope checked that matches no finding is stale and fails (OUTPUT_EXCEPTION_STALE), as
// does one without a scope (OUTPUT_EXCEPTION_SCOPE), so the list cannot outlive its fixes.

const TIMESTAMP_KEY = /^(at|[a-z][A-Za-z0-9]*At)$/;
const UNIT_SUFFIX = /At(Ms|S|Secs|Seconds|Us|Ns)$/;
const SESSION_KEY = /^(child|childId|childSession|childSessionId|sessionId|[a-z][A-Za-z0-9]*SessionId)$/;
const WARNING_KEYS = new Set(["code", "message", "details", "fix"]);

function resolver(root) {
  const defs = root.$defs ?? root.definitions ?? {};
  return (s) => {
    let seen = 0;
    while (s && typeof s === "object" && typeof s.$ref === "string" && seen++ < 32) {
      const name = s.$ref.replace(/^#\/(\$defs|definitions)\//, "");
      if (s.$ref === "#") s = root;
      else s = defs[name];
    }
    return s;
  };
}

const branchesOf = (s) => s.anyOf ?? s.oneOf;

/** The JSON types `s` allows, `null` aside (`[]`: untyped). */
function typesOf(s, res, depth = 0) {
  s = res(s);
  if (!s || typeof s !== "object" || depth > 8) return [];
  if (s.const !== undefined) return [jsonType(s.const)];
  if (Array.isArray(s.enum)) return [...new Set(s.enum.map(jsonType))].filter((t) => t !== "null");
  if (s.type !== undefined) {
    const t = (Array.isArray(s.type) ? s.type : [s.type]).filter((x) => x !== "null");
    return [...new Set(t.map((x) => (x === "integer" ? "number" : x)))];
  }
  const br = branchesOf(s);
  if (br) return [...new Set(br.filter((b) => !nonFinite(res(b))).flatMap((b) => typesOf(b, res, depth + 1)))];
  if (s.allOf) return [...new Set(s.allOf.flatMap((b) => typesOf(b, res, depth + 1)))];
  if (s.properties) return ["object"];
  return [];
}

/** Effect's JSON Schema of a number allows `"NaN"`, `"Infinity"` and `"-Infinity"` as a string
 * branch: that is the number's own encoding, not a second type. */
const NON_FINITE = new Set(["NaN", "Infinity", "-Infinity"]);
const nonFinite = (b) => b && b.type === "string" && Array.isArray(b.enum) && b.enum.every((v) => NON_FINITE.has(v));

function jsonType(v) {
  if (v === null) return "null";
  if (Array.isArray(v)) return "array";
  return typeof v === "number" ? "number" : typeof v;
}

/** The non-null schemas `s` may be (one for a plain or nullable value). */
function variants(s, res) {
  s = res(s);
  const br = s && branchesOf(s);
  if (!br) return s ? [s] : [];
  return br.map(res).filter((b) => b && !(b.type === "null" || (Array.isArray(b.type) && b.type.length === 1 && b.type[0] === "null")));
}

const isObject = (s) => s && (s.type === "object" || (Array.isArray(s.type) && s.type.includes("object")) || s.properties !== undefined);
const literal = (p) => (p.const !== undefined ? p.const : Array.isArray(p.enum) && p.enum.length === 1 ? p.enum[0] : undefined);

function isUnixMs(s, res) {
  const v = variants(s, res);
  return v.length > 0 && v.every((x) => x.format === "unix-ms" && typesOf(x, res).every((t) => t === "number"));
}

function checkUnion(s, res, where, out) {
  const br = variants(s, res);
  if (br.length < 2 || !br.some(isObject)) return;
  if (!br.every(isObject)) {
    out.push(["OUTPUT_UNION_TAG", where.key, `${where.id}: ${where.path}: a union mixes objects and other values; give it one type`]);
    return;
  }
  const first = br[0].properties ?? {};
  const tag = Object.keys(first).find((k) => {
    const lits = br.map((b) => {
      const p = b.properties?.[k];
      return p && (b.required ?? []).includes(k) ? literal(res(p)) : undefined;
    });
    return lits.every((l) => typeof l === "string") && new Set(lits).size === lits.length;
  });
  if (tag === undefined) {
    out.push(["OUTPUT_UNION_TAG", where.key, `${where.id}: ${where.path}: a union of ${br.length} objects has no tag (a key every branch requires, with a distinct string literal)`]);
  }
}

function checkWarnings(key, s, res, where, out) {
  if (key === "warning") {
    out.push(["OUTPUT_WARNING", key, `${where.id}: ${where.path}: a warning goes in \`warnings\`, a list of {code, message, details?, fix?}`]);
    return;
  }
  const v = variants(s, res);
  const isArray = (x) => x.type === "array" || (Array.isArray(x.type) && x.type.includes("array"));
  const items = v.length === 1 && isArray(v[0]) ? variants(v[0].items ?? {}, res) : [];
  const ok =
    items.length === 1 &&
    isObject(items[0]) &&
    Object.keys(items[0].properties ?? {}).every((k) => WARNING_KEYS.has(k)) &&
    ["code", "message"].every((k) => (items[0].required ?? []).includes(k)) &&
    ["code", "message", "fix"].every((k) => {
      const p = items[0].properties?.[k];
      return p === undefined || typesOf(p, res).every((t) => t === "string");
    });
  if (!ok) out.push(["OUTPUT_WARNING", key, `${where.id}: ${where.path}: warnings are a list of {code, message, details?, fix?}`]);
}

function checkTimestamp(key, s, res, where, fin, out) {
  const types = typesOf(s, res);
  const named = TIMESTAMP_KEY.test(key);
  const ms = isUnixMs(s, res);
  if (UNIT_SUFFIX.test(key)) {
    out.push(["OUTPUT_TIMESTAMP", key, `${where.id}: ${where.path}: a timestamp's key ends in \`At\`; its unit is always milliseconds`]);
  } else if (ms && !named) {
    out.push(["OUTPUT_TIMESTAMP", key, `${where.id}: ${where.path}: a timestamp's key ends in \`At\``]);
  } else if (named && types.every((t) => t === "object")) {
    // a timeline position (a `Rational`), not a wall-clock time
  } else if (named && key !== "at" && !types.every((t) => t === "number")) {
    out.push(["OUTPUT_TIMESTAMP", key, `${where.id}: ${where.path}: a key ending in \`At\` is a timestamp, integer milliseconds since the epoch`]);
  } else if (named && types.length > 0 && types.every((t) => t === "number")) {
    // Outside fin's own outputs a schema cannot say the unit; fin's `UnixMs` checks every value
    // it relays, so a number passes here.
    if (fin && !ms) {
      out.push(["OUTPUT_TIMESTAMP", key, `${where.id}: ${where.path}: a timestamp is integer milliseconds since the epoch${fin ? " (`UnixMs`, format unix-ms)" : ""}`]);
    }
  }
}

function walk(s, res, where, ctx, seen) {
  s = res(s);
  if (!s || typeof s !== "object") return;
  if (seen.has(s)) return;
  seen.add(s);
  checkUnion(s, res, where, ctx.out);
  for (const b of branchesOf(s) ?? []) walk(b, res, where, ctx, seen);
  for (const b of s.allOf ?? []) walk(b, res, where, ctx, seen);
  for (const [key, p] of Object.entries(s.properties ?? {})) {
    const at = { id: where.id, key, path: where.path === "(root)" ? key : `${where.path}.${key}` };
    const types = typesOf(p, res);
    if (types.length > 0) {
      const byType = (ctx.keys[key] ??= {});
      for (const t of types) (byType[t] ??= []).push(`${at.id} (${at.path})`);
    }
    checkTimestamp(key, p, res, at, ctx.fin, ctx.out);
    if (key === "warnings" || key === "warning") checkWarnings(key, p, res, at, ctx.out);
    if (SESSION_KEY.test(key)) ctx.out.push(["OUTPUT_SESSION_KEY", key, `${at.id}: ${at.path}: a session id's key is \`session\` (another session's \`<role>Session\`)`]);
    walk(p, res, at, ctx, new Set(seen));
  }
  if (s.items && typeof s.items === "object") walk(s.items, res, { ...where, path: `${where.path}[]` }, ctx, seen);
  if (s.additionalProperties && typeof s.additionalProperties === "object") walk(s.additionalProperties, res, { ...where, path: `${where.path}{}` }, ctx, seen);
}

/**
 * The findings for `outputs` ({id: JSON Schema}), each `RULE: <id>: <path>: why` (or, for a
 * key's types, `OUTPUT_KEY_TYPE: <key> is …`). `fin`: fin's own outputs (a timestamp is a
 * `UnixMs`). `exceptions`: [{rule, key, scope}] still allowed; those of this scope (`fin` or
 * `rpc`) that match no finding are findings too, as is (in the `fin` check) one with no scope.
 */
export function conventions(outputs, { fin = false, exceptions = [] } = {}) {
  const ctx = { out: [], keys: {}, fin };
  for (const id of Object.keys(outputs).sort()) {
    const root = outputs[id];
    walk(root, resolver(root), { id, key: "", path: "(root)" }, ctx, new Set());
  }
  for (const [key, byType] of Object.entries(ctx.keys)) {
    const types = Object.keys(byType);
    if (types.length < 2) continue;
    const where = types
      .sort((a, b) => byType[a].length - byType[b].length || a.localeCompare(b))
      .map((t) => `${t} in ${[...new Set(byType[t])].slice(0, 3).join(", ")}${byType[t].length > 3 ? ", …" : ""}`)
      .join("; ");
    ctx.out.push(["OUTPUT_KEY_TYPE", key, `${key} is ${where}`]);
  }
  const scope = fin ? "fin" : "rpc";
  const id = (e) => `${e.rule} ${e.key}`;
  const mine = exceptions.filter((e) => e.scope === scope);
  const allowed = new Set(mine.map(id));
  const found = new Set(ctx.out.map(([rule, key]) => `${rule} ${key}`));
  const out = ctx.out.filter(([rule, key]) => !allowed.has(`${rule} ${key}`)).map(([rule, , msg]) => `${rule}: ${msg}`);
  for (const e of mine) {
    if (!found.has(id(e))) out.push(`OUTPUT_EXCEPTION_STALE: ${id(e)} (${scope}) matches no finding; remove it from the allow-list`);
  }
  if (fin) {
    for (const e of exceptions) {
      if (e.scope !== "fin" && e.scope !== "rpc") out.push(`OUTPUT_EXCEPTION_SCOPE: ${id(e)} has no scope; give it \`scope: "fin"\` or \`"rpc"\``);
    }
  }
  return [...new Set(out)];
}

/** The exceptions `after` lists that `before` did not (`undefined`: no such file). */
export function exceptionsAdded(before, after) {
  if (before === undefined || after === undefined) return [];
  const id = (e) => `${e.rule} ${e.key}${e.scope === undefined ? "" : ` (${e.scope})`}`;
  const had = new Set(JSON.parse(before).map(id));
  return JSON.parse(after)
    .map(id)
    .filter((k) => !had.has(k));
}
