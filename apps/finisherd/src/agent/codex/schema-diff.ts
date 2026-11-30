// The Codex protocol schema diff (#874, judge decisions of 2026-11-30): what a Codex app server's
// JSON Schema bundle (`codex app-server generate-json-schema`, `codex_app_server_protocol.schemas.json`)
// changes against another. Shared by detection (`drift.ts`: the user's Codex against the vendored
// `vendor/codex/<pin>/`) and the pin tool (`scripts/codex-pin.mjs --check`). Pure, with no imports,
// in erasable TypeScript so a `.mjs` script loads it as it is.
//
// Each definition (`definitions.X`, and the `v2` namespace's as `v2/X`, their `$ref` paths) is
// compared with its namesake. Annotations (`description`, `title`, `$schema`, `examples`,
// `default`) are not protocol. A change is:
// - **added**: a new definition, a new optional property, a new union member (a method, a
//   notification, a tagged variant; matched by `title`, else the `method` or `type` tag, else
//   its `$ref`), a new enum value;
// - **incompatible**: a definition, property, union member or enum value removed; a new required
//   property; a property required or optional now that was not; any other keyword changed (a
//   type, a `$ref`, a format, nullable now);
// - **sensitive**: any change, additive or not, in an approval or sandbox type: a definition
//   whose name says so (`SENSITIVE`) or one such a definition reaches through its `$ref`s, or a
//   property or union member of any message whose name says so (`ThreadStartParams.sandbox`, a
//   new `…/requestApproval` request). Sensitive changes are reported by definition name.

/** Names of approval and sandbox types, fields and members. */
export const SENSITIVE = /approv|sandbox|permission/i;

const ANNOTATIONS = new Set(["description", "title", "$schema", "examples", "default"]);
const KEYWORDS = new Set(["type", "properties", "required", "oneOf", "anyOf", "allOf", "enum", "const", "$ref", "items", "additionalProperties", "format", "minimum", "maximum", "minItems", "maxItems", "pattern", ...ANNOTATIONS]);

type Json = null | boolean | number | string | Json[] | { [k: string]: Json };
type Obj = { [k: string]: Json };

export interface SchemaDrift {
  /** Additive changes outside approval and sandbox types, as paths (`Type.field`, `Type[member]`, `Type: value`). */
  readonly added: string[];
  /** The approval and sandbox types any change touched. */
  readonly sensitive: string[];
  /** Removals and incompatible changes outside approval and sandbox types, as paths. */
  readonly incompatible: string[];
}

const isObj = (v: unknown): v is Obj => typeof v === "object" && v !== null && !Array.isArray(v);

/** A definitions entry that is a namespace (`v2`): an object of schemas with no schema keyword. */
const isNamespace = (v: Json): v is Obj => isObj(v) && Object.keys(v).length > 0 && Object.keys(v).every((k) => !KEYWORDS.has(k)) && Object.values(v).every(isObj);

/** Every definition of `bundle` by its `$ref` path below `#/definitions/` (`v2/Turn`). */
export function flattenDefinitions(bundle: unknown): Map<string, Json> {
  const out = new Map<string, Json>();
  const go = (defs: Obj, prefix: string) => {
    for (const [k, v] of Object.entries(defs)) {
      if (isNamespace(v)) go(v, `${prefix}${k}/`);
      else out.set(`${prefix}${k}`, v);
    }
  };
  if (isObj(bundle) && isObj(bundle.definitions)) go(bundle.definitions, "");
  return out;
}

const refName = (ref: string): string => ref.replace(/^#\/definitions\//, "");

/** Every `$ref` under `v`. */
function refsOf(v: Json, out: Set<string> = new Set()): Set<string> {
  if (Array.isArray(v)) for (const x of v) refsOf(x, out);
  else if (isObj(v)) {
    for (const [k, x] of Object.entries(v)) {
      if (k === "$ref" && typeof x === "string") out.add(refName(x));
      else refsOf(x, out);
    }
  }
  return out;
}

/** The approval and sandbox types of `bundle`: named so, and everything they reach. */
export function sensitiveTypes(bundle: unknown): Set<string> {
  const defs = flattenDefinitions(bundle);
  const out = new Set<string>();
  const todo = [...defs.keys()].filter((n) => SENSITIVE.test(n.split("/").at(-1)!));
  while (todo.length > 0) {
    const n = todo.pop()!;
    if (out.has(n) || !defs.has(n)) continue;
    out.add(n);
    for (const r of refsOf(defs.get(n)!)) if (!out.has(r)) todo.push(r);
  }
  return out;
}

/** `v` without annotations, keys sorted: what two schemas are compared by. */
function canon(v: Json): Json {
  if (Array.isArray(v)) return v.map(canon);
  if (!isObj(v)) return v;
  const o: Obj = {};
  for (const k of Object.keys(v).sort()) if (!ANNOTATIONS.has(k)) o[k] = canon(v[k]!);
  return o;
}
const same = (a: Json | undefined, b: Json | undefined): boolean => JSON.stringify(a === undefined ? null : canon(a)) === JSON.stringify(b === undefined ? null : canon(b));

/** A union member's name (module docs). */
function memberKey(m: Json): string {
  if (!isObj(m)) return JSON.stringify(m);
  if (typeof m.title === "string") return m.title;
  const props = isObj(m.properties) ? m.properties : {};
  for (const tag of ["method", "type"]) {
    const t = props[tag];
    if (isObj(t) && Array.isArray(t.enum) && t.enum.length === 1 && typeof t.enum[0] === "string") return t.enum[0];
  }
  if (typeof m.$ref === "string") return refName(m.$ref);
  return JSON.stringify(canon(m));
}

interface Change {
  readonly kind: "added" | "incompatible";
  readonly path: string;
  /** A name on the way (a property, a member) is an approval or sandbox one. */
  readonly sensitiveName: boolean;
}

function diffNode(a: Json, b: Json, path: string, sens: boolean, out: Change[]): void {
  if (same(a, b)) return;
  const push = (kind: Change["kind"], p: string, s: boolean): void => {
    out.push({ kind, path: p, sensitiveName: s });
  };
  if (!isObj(a) || !isObj(b)) return push("incompatible", path, sens);
  const keys = new Set([...Object.keys(a), ...Object.keys(b)].filter((k) => !ANNOTATIONS.has(k)));
  for (const k of keys) {
    const x = a[k];
    const y = b[k];
    if (same(x, y)) continue;
    if (k === "properties" && isObj(x) && isObj(y)) {
      const reqB = new Set(Array.isArray(b.required) ? b.required : []);
      for (const p of Object.keys(x)) {
        const s = sens || SENSITIVE.test(p);
        if (!(p in y)) push("incompatible", `${path}.${p}`, s);
        else diffNode(x[p]!, y[p]!, `${path}.${p}`, s, out);
      }
      for (const p of Object.keys(y)) if (!(p in x)) push(reqB.has(p) ? "incompatible" : "added", `${path}.${p}`, sens || SENSITIVE.test(p));
    } else if (k === "required" && (Array.isArray(x) || x === undefined) && (Array.isArray(y) || y === undefined)) {
      // Only properties both sides have: a removed or added one is reported as such above.
      const pa = isObj(a.properties) ? a.properties : {};
      const pb = isObj(b.properties) ? b.properties : {};
      const ra = new Set((x ?? []) as Json[]);
      const rb = new Set((y ?? []) as Json[]);
      for (const p of Object.keys(pa)) {
        if (!(p in pb)) continue;
        if (ra.has(p) !== rb.has(p)) push("incompatible", `${path}.${p}`, sens || SENSITIVE.test(p));
      }
    } else if (k === "enum" && Array.isArray(x) && Array.isArray(y)) {
      const sa = new Set(x.map((v) => JSON.stringify(v)));
      const sb = new Set(y.map((v) => JSON.stringify(v)));
      const show = (v: string) => (v.startsWith('"') ? (JSON.parse(v) as string) : v);
      for (const v of sa) if (!sb.has(v)) push("incompatible", `${path}: ${show(v)}`, sens);
      for (const v of sb) if (!sa.has(v)) push("added", `${path}: ${show(v)}`, sens);
    } else if ((k === "oneOf" || k === "anyOf") && Array.isArray(x) && Array.isArray(y)) {
      const ma = new Map(x.map((m) => [memberKey(m), m] as const));
      const mb = new Map(y.map((m) => [memberKey(m), m] as const));
      for (const [key, m] of ma) {
        const s = sens || SENSITIVE.test(key);
        const n = mb.get(key);
        if (n === undefined) push("incompatible", `${path}[${key}]`, s);
        else diffNode(m, n, `${path}[${key}]`, s, out);
      }
      for (const key of mb.keys()) if (!ma.has(key)) push("added", `${path}[${key}]`, sens || SENSITIVE.test(key));
    } else if (k === "items" && x !== undefined && y !== undefined) {
      diffNode(x, y, `${path}[]`, sens, out);
    } else {
      push("incompatible", path, sens);
    }
  }
}

/** What `candidate` changes against `reference` (module docs); paths sorted, each once. */
export function diffCodexSchema(reference: unknown, candidate: unknown): SchemaDrift {
  const a = flattenDefinitions(reference);
  const b = flattenDefinitions(candidate);
  const sensitive = new Set([...sensitiveTypes(reference), ...sensitiveTypes(candidate)]);
  const added = new Set<string>();
  const incompatible = new Set<string>();
  const touched = new Set<string>();
  for (const [name, def] of a) {
    const other = b.get(name);
    const changes: Change[] = [];
    if (other === undefined) changes.push({ kind: "incompatible", path: name, sensitiveName: false });
    else diffNode(def, other, name, false, changes);
    for (const c of changes) {
      if (sensitive.has(name) || c.sensitiveName) touched.add(name);
      else (c.kind === "added" ? added : incompatible).add(c.path);
    }
  }
  for (const name of b.keys()) {
    if (a.has(name)) continue;
    if (sensitive.has(name)) touched.add(name);
    else added.add(name);
  }
  const sorted = (s: Set<string>) => [...s].sort();
  return { added: sorted(added), sensitive: sorted(touched), incompatible: sorted(incompatible) };
}
