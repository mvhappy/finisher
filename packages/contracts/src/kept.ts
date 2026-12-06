// A value relayed as stored (#740, #771): its keys in its writer's order, members this build does
// not name kept (D39). Effect's structs write their own field order and drop other keys, so
// `kept` checks the value against a typed schema and passes the object through untouched; its
// JSON Schema is the typed one's. A node's payload (`agent-payloads.ts`) and the media job
// results the RPCs relay (`media-results.ts`) are typed this way: typing changes no byte.
import { Schema } from "effect";

/** The JSON Schema of `s`, inline (a payload's schemas name no definitions). */
export function inline(s: Schema.Top): Record<string, unknown> {
  const doc = Schema.toJsonSchemaDocument(s);
  if (Object.keys(doc.definitions ?? {}).length > 0) throw new Error("a kept payload's schema must not reference definitions");
  return doc.schema as Record<string, unknown>;
}

/**
 * Whether payloads are checked against their kind (#771): only under `FIN_STRICT_ERRORS=1`, the
 * tests' switch (`vitest.config.ts`, `scripts/e2e.mjs`, `fin`'s test server), read at each check.
 */
export const strictPayloads = (): boolean => (globalThis as { process?: { env?: Record<string, string | undefined> } }).process?.env?.FIN_STRICT_ERRORS === "1";

/**
 * The annotation of a kept value's check that holds the schema it is typed by: the check's own
 * schema is `Any`, so what reads types from schemas (the page contracts' generator,
 * `scripts/generate-page.mjs`) finds the typed one here.
 */
export const KEPT_TYPED = "keptTyped";

/**
 * An object passed through untouched (its key order and members it does not name kept): typed as
 * `typed`'s type; its JSON Schema `typed`'s. Checked against `typed` only when `strictPayloads()`:
 * a test fails on a writer that broke its kind's record, production relays the payload as stored.
 */
export function kept<S extends Schema.Top>(typed: S): Schema.Codec<S["Type"], { readonly [k: string]: unknown }> {
  const is = Schema.is(typed as unknown as Schema.Codec<unknown>);
  const json = inline(typed);
  // On `Any` (`{}`), the filter's JSON Schema is the whole schema, not an `allOf` member (`Unknown` drops it).
  return Schema.Any.check(Schema.makeFilter((v) => !strictPayloads() || is(v), { expected: "the payload of its kind", toJsonSchema: () => json, [KEPT_TYPED]: typed })) as unknown as Schema.Codec<S["Type"], { readonly [k: string]: unknown }>;
}


/** An empty object (`{}`): typed so (`{type: object, additionalProperties: false}`), any member a test's strict check refuses. */
export const EmptyObject: Schema.Codec<Record<string, never>> = Schema.Any.check(
  Schema.makeFilter((v) => !strictPayloads() || (typeof v === "object" && v !== null && !Array.isArray(v) && Object.keys(v).length === 0), {
    expected: "an empty object",
    toJsonSchema: () => ({ type: "object", additionalProperties: false }),
    [KEPT_TYPED]: Schema.Struct({}),
  }),
) as unknown as Schema.Codec<Record<string, never>>;
