// The Codex protocol schema diff (#874, judge decisions of 2026-11-30): what a Codex app server's
// JSON Schema bundle (`codex app-server generate-json-schema`, `codex_app_server_protocol.schemas.json`)
// changes against another. Shared by detection (`drift.ts`: the user's Codex against the vendored
// `vendor/codex/<pin>/`) and the pin tool (`scripts/codex-pin.mjs --check`). Pure, with no imports,
// in erasable TypeScript so a `.mjs` script loads it as it is.
//
// An allowlist (review of 8f5231eb5): each definition (`definitions.X`, the `v2` namespace's as
// `v2/X`, their `$ref` paths) is compared with its namesake, and a change is **added** only when
// it is one of these, which tighten nothing:
// - a new definition, or a new entry of a `$defs` or `definitions` map inside one;
// - a new member of a method union (`VARIANT_UNIONS`: the request and notification unions), with
//   a method no member had;
// - an annotation (`description`, `title`, `examples`) changed where a schema sits (a schema, a
//   map's values, `items` and the other one-schema keywords, a list's members), never as a name
//   in a map or a value in data (`const`, `enum`).
// Every other difference is **incompatible**: a removal, a new property (optional too), a new
// `required` entry, a `type`, `const` or `enum` changed, a new branch of a `oneOf` inside a
// payload, a keyword present now that was absent. Uncertainty refuses (the judge's rule).
// A change is **sensitive** instead, whatever its kind, when it touches an approval or sandbox
// type: a definition whose name says so (`SENSITIVE`) or one such a definition reaches through
// its `$ref`s; a property or member named so (`ThreadStartParams.sandbox`, a `…/requestApproval`
// request); or a part (a definition, a member, a changed value) that carries one: whose payload
// reaches a named approval or sandbox definition through `$ref`s under any composition
// (`reachingTypes`), or names one in a property, a title or a method tag (review of f8ae69812: a
// new `item/confirm` request whose params are `allOf` an approval's). Reported by definition name.

/** Names of approval and sandbox types, fields and members. */
export const SENSITIVE = /approv|sandbox|permission/i;

/** Keywords that tighten nothing, where a schema sits (module docs). */
const ANNOTATIONS = new Set(["description", "title", "examples"]);
/** The protocol's method unions: a new member with a new method is additive (module docs). */
export const VARIANT_UNIONS: ReadonlySet<string> = new Set(["ServerRequest", "ServerNotification", "ClientRequest", "ClientNotification"]);
/** Keywords whose value maps names to schemas: its keys are names, never annotations. */
const MAPS = new Set(["properties", "patternProperties", "definitions", "$defs", "dependentSchemas"]);
/** Keywords whose value is one schema (`items` may also be a list of them, an older draft's). */
const ONE = new Set(["items", "additionalItems", "additionalProperties", "unevaluatedItems", "unevaluatedProperties", "propertyNames", "contains", "not", "if", "then", "else"]);
/** Keywords whose value is a list of schemas. */
const LISTS = new Set(["allOf", "anyOf", "oneOf", "prefixItems"]);
const KEYWORDS = new Set(["type", "properties", "required", "oneOf", "anyOf", "allOf", "enum", "const", "$ref", "items", "additionalProperties", "format", "minimum", "maximum", "minItems", "maxItems", "pattern", "$schema", "default", ...ANNOTATIONS]);

type Json = null | boolean | number | string | Json[] | { [k: string]: Json };
type Obj = { [k: string]: Json };

export interface SchemaDrift {
  /** Allowed changes outside approval and sandbox types (module docs), as paths (`Type`, `Type[method]`, `Type.$defs.X`). */
  readonly added: string[];
  /** The approval and sandbox types any change touched. */
  readonly sensitive: string[];
  /** Every other change outside approval and sandbox types, as paths (`Type.properties.x.type`). */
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
function canonAt(k: string, v: Json): Json {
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
const text = (v: Json | undefined): string | undefined => (v === undefined ? undefined : JSON.stringify(v));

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

interface Change {
  readonly kind: "added" | "incompatible";
  readonly path: string;
  /** It touches an approval or sandbox type (module docs). */
  readonly sensitive: boolean;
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
    if (typeof v === "string" && v.startsWith("#/") && ctx.reach.has(refName(v))) return true;
    for (const r of refsOf(v)) if (ctx.reach.has(r)) return true;
    if (namesSensitive(v)) return true;
  }
  return false;
}

/**
 * Every difference of canonical `a` and `b` (`canon`) under `path`, each incompatible but a new
 * entry of a `$defs` or `definitions` map (module docs). `map` is the keyword `a` and `b` are the
 * value of, when it maps names to schemas.
 */
function differences(a: Json | undefined, b: Json | undefined, path: string, sens: boolean, ctx: Ctx, map?: string): void {
  if (text(a) === text(b)) return;
  if (isObj(a) && isObj(b)) {
    for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
      const x = has(a, k) ? a[k] : undefined;
      const y = has(b, k) ? b[k] : undefined;
      const s = sens || (map !== undefined && SENSITIVE.test(k));
      if (x === undefined && (map === "$defs" || map === "definitions")) ctx.out.push({ kind: "added", path: `${path}.${k}`, sensitive: s || carries(ctx, y) });
      else differences(x, y, `${path}.${k}`, s, ctx, map === undefined && MAPS.has(k) ? k : undefined);
    }
    return;
  }
  ctx.out.push({ kind: "incompatible", path, sensitive: sens || carries(ctx, a, b) });
}

/** A method union (`VARIANT_UNIONS`) compared member by member, by method (module docs). */
function unionChanges(a: Obj, b: Obj, name: string, ctx: Ctx): void {
  const list = Array.isArray(a.oneOf) ? "oneOf" : "anyOf";
  const xs = a[list];
  const ys = b[list];
  const rest = (o: Obj) => Object.fromEntries(Object.entries(o).filter(([k]) => k !== list)) as Obj;
  if (!Array.isArray(xs) || !Array.isArray(ys)) return differences(a, b, name, false, ctx);
  differences(rest(a), rest(b), name, false, ctx);
  const group = (ms: Json[]) => {
    const g = new Map<string, Json[]>();
    for (const m of ms) {
      const key = tagOf(m) ?? `?${JSON.stringify(m)}`;
      g.set(key, [...(g.get(key) ?? []), m]);
    }
    return g;
  };
  const ga = group(xs);
  const gb = group(ys);
  for (const [key, ma] of ga) {
    const mb = gb.get(key) ?? [];
    const s = SENSITIVE.test(key);
    // Members that share a method are compared as one list (review of ec8451e37).
    if (ma.length === 1 && mb.length === 1) differences(ma[0], mb[0], `${name}[${key}]`, s, ctx);
    else if (text(ma) !== text(mb)) ctx.out.push({ kind: "incompatible", path: `${name}[${key}]`, sensitive: s || carries(ctx, ma, mb) });
  }
  for (const [key, mb] of gb) {
    if (ga.has(key)) continue;
    // A new method is allowed; a member with no method, or two of one, is not.
    const kind = key.startsWith("?") || mb.length > 1 ? "incompatible" : "added";
    ctx.out.push({ kind, path: `${name}[${key.startsWith("?") ? "member" : key}]`, sensitive: SENSITIVE.test(key) || carries(ctx, mb) });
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
    const ctx: Ctx = { reach, out: [] };
    if (other === undefined) ctx.out.push({ kind: "incompatible", path: name, sensitive: reach.has(name) || namesSensitive(def) });
    else {
      const x = canon(def);
      const y = canon(other);
      if (VARIANT_UNIONS.has(name) && isObj(x) && isObj(y)) unionChanges(x, y, name, ctx);
      else differences(x, y, name, false, ctx);
    }
    for (const c of ctx.out) {
      if (sensitive.has(name) || c.sensitive) touched.add(name);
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
