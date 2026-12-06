// A request payload that refuses every key it does not name (plan 8K Task 10: a surface write's
// schemas, and `plugin.command.run`'s, which never carries an action reference, inputs or a
// token). Effect's structs drop other keys when they decode; this one is a schema error instead,
// as the Rust request types' `deny_unknown_fields`. The struct's `fields` stay readable, so a
// rule's tests read its payload's fields as any struct's.
import { Schema } from "effect";

const keysIn = (allowed: ReadonlySet<string>) => (v: unknown): boolean | string =>
  typeof v !== "object" || v === null || Array.isArray(v) ? true : Object.keys(v).find((k) => !allowed.has(k)) === undefined || `no member ${Object.keys(v).find((k) => !allowed.has(k))!}`;

/** `Schema.Struct(fields)`, refusing any other key (`deny_unknown_fields`); its JSON Schema says `additionalProperties: false`. */
export function strictStruct<const F extends Schema.Struct.Fields>(fields: F): Schema.Codec<Schema.Struct<F>["Type"], Schema.Struct<F>["Encoded"]> & { readonly fields: F } {
  const typed = Schema.Struct(fields);
  const json = { ...(Schema.toJsonSchemaDocument(typed).schema as Record<string, unknown>), additionalProperties: false };
  const raw = Schema.Any.check(Schema.makeFilter(keysIn(new Set(Object.keys(fields))), { expected: "no member it does not name", toJsonSchema: () => json }));
  return Object.assign(raw.pipe(Schema.decodeTo(typed)), { fields }) as unknown as Schema.Codec<Schema.Struct<F>["Type"], Schema.Struct<F>["Encoded"]> & { readonly fields: F };
}

