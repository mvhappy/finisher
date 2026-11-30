// The Codex protocol schema diff (#874, judge decisions of 2026-11-30): what a Codex app server's
// JSON Schema bundle (`codex app-server generate-json-schema`, `codex_app_server_protocol.schemas.json`)
// changes against another. Shared by detection (`drift.ts`: the user's Codex against the vendored
// `vendor/codex/<pin>/`) and the pin tool (`scripts/codex-pin.mjs --check`). Pure, with no imports,
// in erasable TypeScript so a `.mjs` script loads it as it is.
//
// Each definition (`definitions.X`, and the `v2` namespace's as `v2/X`, their `$ref` paths) is
// compared with its namesake. Annotations (`description`, `title`, `$schema`, `examples`,
// `default`) are not protocol, as keywords of a schema; as names in a map of schemas
// (`properties`, `patternProperties`, `definitions`, `$defs`) they are (review of f8ae69812). A
// change is:
// - **added**: a new definition, a new optional property, a new union member (a method, a
//   notification, a tagged variant; matched by `title`, else the `method` or `type` tag, else
//   its `$ref`), a new enum value;
// - **incompatible**: a definition, property, union member or enum value removed; a new required
//   property; a property required or optional now that was not; any other keyword changed (a
//   type, a `$ref`, a format, nullable now);
// - **sensitive**: any change, additive or not, in an approval or sandbox type: a definition
//   whose name says so (`SENSITIVE`) or one such a definition reaches through its `$ref`s, or a
//   property or union member of any message whose name says so (`ThreadStartParams.sandbox`, a
//   new `…/requestApproval` request); and any added, removed or changed part (a definition, a
//   property, a request, notification or response variant, a keyword's value) that carries one:
//   whose payload reaches a named approval or sandbox definition through `$ref`s under any
//   composition (`allOf`, `oneOf`, `anyOf`, nested at any depth: `reachingTypes`), or names one in
//   a property, a title or a method tag (review of f8ae69812: a new `item/confirm` request whose
//   params are `allOf` an approval's). Sensitive changes are reported by definition name.

/** Names of approval and sandbox types, fields and members. */
export const SENSITIVE = /approv|sandbox|permission/i;

const ANNOTATIONS = new Set(["description", "title", "$schema", "examples", "default"]);
/** Keywords whose value maps names to schemas: its keys are names, never annotations. */
const MAPS = new Set(["properties", "patternProperties", "definitions", "$defs", "dependentSchemas"]);
/** Keywords whose value is one schema (`items` may also be a list of them, an older draft's). */
const ONE = new Set(["items", "additionalItems", "additionalProperties", "unevaluatedItems", "unevaluatedProperties", "propertyNames", "contains", "not", "if", "then", "else"]);
/** Keywords whose value is a list of schemas. */
const LISTS = new Set(["allOf", "anyOf", "oneOf", "prefixItems"]);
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

const refName = (ref: string): string => ref.replace(/^#\/(?:definitions|\$defs)\//, "");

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

/**
 * The approval and sandbox types proper of `bundle`: named so, and what only they use (a decision
 * enum such as `ReviewDecision`), never a shared type (`v2/ThreadId`) they also reach.
 */
export function approvalTypes(bundle: unknown): Set<string> {
  const refs = new Map([...flattenDefinitions(bundle)].map(([n, d]) => [n, refsOf(d)] as const));
  const out = new Set([...refs.keys()].filter((n) => SENSITIVE.test(n.split("/").at(-1)!)));
  const users = new Map<string, string[]>();
  for (const [n, rs] of refs) for (const r of rs) if (r !== n) users.set(r, [...(users.get(r) ?? []), n]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const [n, us] of users) {
      if (out.has(n) || !refs.has(n)) continue;
      if (us.every((u) => out.has(u))) {
        out.add(n);
        grew = true;
      }
    }
  }
  return out;
}

/**
 * The definitions of `bundle` that carry an approval or sandbox type (`seeds`, default
 * `approvalTypes(bundle)`): one of them, or one reaching one through its `$ref`s, whatever
 * composition holds them and at any depth (module docs).
 */
export function reachingTypes(bundle: unknown, seeds: ReadonlySet<string> = approvalTypes(bundle)): Set<string> {
  const refs = new Map([...flattenDefinitions(bundle)].map(([n, d]) => [n, refsOf(d)] as const));
  const out = new Set([...refs.keys()].filter((n) => seeds.has(n) || SENSITIVE.test(n.split("/").at(-1)!)));
  for (let grew = true; grew; ) {
    grew = false;
    for (const [n, rs] of refs) {
      if (out.has(n)) continue;
      for (const r of rs) {
        if (out.has(r)) {
          out.add(n);
          grew = true;
          break;
        }
      }
    }
  }
  return out;
}

/** Whether a part of a schema names an approval or sandbox thing: a property, a title, a method tag. */
function namesSensitive(v: Json): boolean {
  if (Array.isArray(v)) return v.some(namesSensitive);
  if (!isObj(v)) return false;
  if (typeof v.title === "string" && SENSITIVE.test(v.title)) return true;
  const tag = tagOf(v);
  if (tag !== undefined && SENSITIVE.test(tag)) return true;
  for (const [k, x] of Object.entries(v)) {
    if (MAPS.has(k) && isObj(x) && Object.keys(x).some((n) => SENSITIVE.test(n))) return true;
    if ((MAPS.has(k) || ONE.has(k) || LISTS.has(k)) && namesSensitive(isObj(x) && MAPS.has(k) ? Object.values(x) : x)) return true;
  }
  return false;
}

/** `v` verbatim, its object keys sorted: data compared as it is. */
function sorted(v: Json): Json {
  if (Array.isArray(v)) return v.map(sorted);
  if (!isObj(v)) return v;
  const o = bare();
  for (const k of Object.keys(v).sort()) put(o, k, sorted(v[k]!));
  return o;
}

/** An object with no prototype: a key named `__proto__` is a key like any other (review of 61e61238c). */
const bare = (): Obj => Object.create(null) as Obj;
/** Sets `k` as an own property, never through a setter (`__proto__`). */
const put = (o: Obj, k: string, v: Json): void => {
  Object.defineProperty(o, k, { value: v, enumerable: true, writable: true, configurable: true });
};
const has = (o: Obj, k: string): boolean => Object.prototype.hasOwnProperty.call(o, k);

/**
 * Schema `v` as two schemas are compared (module docs, review of ec8451e37): annotations dropped
 * only where a schema is known to sit (this node, a map's values, `items` and the other one-schema
 * keywords, a list's members), every other value copied as it is, keys sorted.
 */
function canon(v: Json): Json {
  if (!isObj(v)) return sorted(v);
  const o = bare();
  for (const k of Object.keys(v).sort()) if (!ANNOTATIONS.has(k)) put(o, k, canonAt(k, v[k]!));
  return o;
}

/** `v` as compared when it is keyword `k`'s value of a schema (`""`: a schema itself). */
function canonAt(k: string, v: Json | undefined): Json {
  if (v === undefined) return null;
  if (k === "") return canon(v);
  if (MAPS.has(k) && isObj(v)) {
    const o = bare();
    for (const n of Object.keys(v).sort()) put(o, n, canon(v[n]!));
    return o;
  }
  if (ONE.has(k)) return Array.isArray(v) ? v.map(canon) : canon(v);
  if (LISTS.has(k) && Array.isArray(v)) return v.map(canon);
  return sorted(v);
}
const same = (a: Json | undefined, b: Json | undefined, k = ""): boolean => JSON.stringify(canonAt(k, a)) === JSON.stringify(canonAt(k, b));

/** A variant's `method` (else `type`) tag: a one-value `enum` or a `const`, read through `allOf`, `oneOf` and `anyOf`. */
function tagOf(m: Json, depth = 0): string | undefined {
  if (!isObj(m) || depth > 16) return undefined;
  const props = isObj(m.properties) ? m.properties : {};
  for (const tag of ["method", "type"]) {
    const t = props[tag];
    if (!isObj(t)) continue;
    if (Array.isArray(t.enum) && t.enum.length === 1 && typeof t.enum[0] === "string") return t.enum[0];
    if (typeof t.const === "string") return t.const;
  }
  for (const k of ["allOf", "oneOf", "anyOf"]) {
    const xs = m[k];
    if (!Array.isArray(xs)) continue;
    for (const x of xs) {
      const t = tagOf(x, depth + 1);
      if (t !== undefined) return t;
    }
  }
  return undefined;
}

/** A union member's name (module docs). */
function memberKey(m: Json): string {
  if (!isObj(m)) return JSON.stringify(m);
  if (typeof m.title === "string") return m.title;
  const tag = tagOf(m);
  if (tag !== undefined) return tag;
  if (typeof m.$ref === "string") return refName(m.$ref);
  return JSON.stringify(canon(m));
}

interface Change {
  readonly kind: "added" | "incompatible";
  readonly path: string;
  /** A name on the way (a property, a member) is an approval or sandbox one. */
  readonly sensitiveName: boolean;
}

/** What a diff knows of both bundles: the definitions that carry an approval or sandbox type. */
interface Ctx {
  readonly reach: ReadonlySet<string>;
  readonly out: Change[];
}

/** Whether a part of a schema carries an approval or sandbox type (module docs). */
function carries(ctx: Ctx, ...vs: (Json | undefined)[]): boolean {
  for (const v of vs) {
    if (v === undefined) continue;
    for (const r of refsOf(v)) if (ctx.reach.has(r)) return true;
    if (namesSensitive(v)) return true;
  }
  return false;
}

function diffNode(a: Json, b: Json, path: string, sens: boolean, ctx: Ctx): void {
  if (same(a, b)) return;
  const push = (kind: Change["kind"], p: string, s: boolean): void => {
    ctx.out.push({ kind, path: p, sensitiveName: s });
  };
  if (!isObj(a) || !isObj(b)) return push("incompatible", path, sens || carries(ctx, a, b));
  const keys = new Set([...Object.keys(a), ...Object.keys(b)].filter((k) => !ANNOTATIONS.has(k)));
  for (const k of keys) {
    const x = a[k];
    const y = b[k];
    if (same(x, y, k)) continue;
    if (MAPS.has(k) && isObj(x) && isObj(y)) {
      // A new name is additive only as an optional property, or a named schema (`$defs`) nothing
      // used before; a new `patternProperties` pattern or `dependentSchemas` entry constrains what
      // was valid (review of 61e61238c), so it is incompatible, as is any name removed.
      const additive = k === "properties" || k === "definitions" || k === "$defs";
      const reqB = new Set(k === "properties" && Array.isArray(b.required) ? b.required : []);
      for (const p of Object.keys(x)) {
        const s = sens || SENSITIVE.test(p);
        if (!has(y, p)) push("incompatible", `${path}.${p}`, s || carries(ctx, x[p]));
        // A changed constraint (a pattern's or a dependency's schema) is incompatible as a whole.
        else if (!additive) {
          if (!same(x[p], y[p])) push("incompatible", `${path}.${p}`, s || carries(ctx, x[p], y[p]));
        } else diffNode(x[p]!, y[p]!, `${path}.${p}`, s, ctx);
      }
      for (const p of Object.keys(y)) if (!has(x, p)) push(additive && !reqB.has(p) ? "added" : "incompatible", `${path}.${p}`, sens || SENSITIVE.test(p) || carries(ctx, y[p]));
    } else if (k === "required" && (Array.isArray(x) || x === undefined) && (Array.isArray(y) || y === undefined)) {
      // Only properties both sides have: a removed or added one is reported as such above.
      const pa = isObj(a.properties) ? a.properties : {};
      const pb = isObj(b.properties) ? b.properties : {};
      const ra = new Set((x ?? []) as Json[]);
      const rb = new Set((y ?? []) as Json[]);
      for (const p of Object.keys(pa)) {
        if (!has(pb, p)) continue;
        if (ra.has(p) !== rb.has(p)) push("incompatible", `${path}.${p}`, sens || SENSITIVE.test(p) || carries(ctx, pa[p], pb[p]));
      }
    } else if (k === "enum" && Array.isArray(x) && Array.isArray(y)) {
      const sa = new Set(x.map((v) => JSON.stringify(v)));
      const sb = new Set(y.map((v) => JSON.stringify(v)));
      const show = (v: string) => (v.startsWith('"') ? (JSON.parse(v) as string) : v);
      for (const v of sa) if (!sb.has(v)) push("incompatible", `${path}: ${show(v)}`, sens);
      for (const v of sb) if (!sa.has(v)) push("added", `${path}: ${show(v)}`, sens);
    } else if ((k === "oneOf" || k === "anyOf") && Array.isArray(x) && Array.isArray(y)) {
      // A variant (a request, a notification, a response) is classified by its name, its method
      // tag and what its payload carries, through every composition (module docs).
      // Members that share a key (a title twice) are compared as one group, in order: a change
      // among them is incompatible, never hidden behind the first of them (review of ec8451e37).
      const group = (xs: Json[]) => {
        const g = new Map<string, Json[]>();
        for (const m of xs) g.set(memberKey(m), [...(g.get(memberKey(m)) ?? []), m]);
        return g;
      };
      const ga = group(x);
      const gb = group(y);
      const ma = new Map<string, Json>();
      const mb = new Map<string, Json>();
      for (const key of new Set([...ga.keys(), ...gb.keys()])) {
        const xa = ga.get(key) ?? [];
        const xb = gb.get(key) ?? [];
        if (xa.length > 1 || xb.length > 1) {
          if (!same(xa, xb, "allOf")) push("incompatible", `${path}[${key}]`, sens || SENSITIVE.test(key) || carries(ctx, xa, xb));
          continue;
        }
        if (xa[0] !== undefined) ma.set(key, xa[0]);
        if (xb[0] !== undefined) mb.set(key, xb[0]);
      }
      for (const [key, m] of ma) {
        const n = mb.get(key);
        const s = sens || SENSITIVE.test(key) || carries(ctx, m, n);
        if (n === undefined) push("incompatible", `${path}[${key}]`, s);
        else diffNode(m, n, `${path}[${key}]`, s, ctx);
      }
      for (const [key, m] of mb) if (!ma.has(key)) push("added", `${path}[${key}]`, sens || SENSITIVE.test(key) || carries(ctx, m));
    } else if (k === "items" && x !== undefined && y !== undefined) {
      diffNode(x, y, `${path}[]`, sens, ctx);
    } else {
      // Any other keyword (`$ref`, `allOf`, a type): what it held and holds now.
      push("incompatible", path, sens || carries(ctx, x, y));
    }
  }
}

/** What `candidate` changes against `reference` (module docs); paths sorted, each once. */
export function diffCodexSchema(reference: unknown, candidate: unknown): SchemaDrift {
  const a = flattenDefinitions(reference);
  const b = flattenDefinitions(candidate);
  const sensitive = new Set([...sensitiveTypes(reference), ...sensitiveTypes(candidate)]);
  // The reference (the reviewed pin) says which types are approval and sandbox ones; each bundle's
  // own references say what reaches them.
  const seeds = approvalTypes(reference);
  const reach = new Set([...reachingTypes(reference, seeds), ...reachingTypes(candidate, seeds)]);
  const added = new Set<string>();
  const incompatible = new Set<string>();
  const touched = new Set<string>();
  for (const [name, def] of a) {
    const other = b.get(name);
    const changes: Change[] = [];
    if (other === undefined) changes.push({ kind: "incompatible", path: name, sensitiveName: reach.has(name) || namesSensitive(def) });
    else diffNode(def, other, name, false, { reach, out: changes });
    for (const c of changes) {
      if (sensitive.has(name) || c.sensitiveName) touched.add(name);
      else (c.kind === "added" ? added : incompatible).add(c.path);
    }
  }
  for (const name of b.keys()) {
    if (a.has(name)) continue;
    if (sensitive.has(name) || reach.has(name) || namesSensitive(b.get(name)!)) touched.add(name);
    else added.add(name);
  }
  const sorted = (s: Set<string>) => [...s].sort();
  return { added: sorted(added), sensitive: sorted(touched), incompatible: sorted(incompatible) };
}
