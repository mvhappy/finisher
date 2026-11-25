// Wire shapes of the output conventions (#571, agent spec §11.2; arch D39 as built): a value
// keeps one JSON type on the wire, whatever its in-memory type. A scalar-or-list value goes out
// as a list, its wildcard the one-element `["*"]`; the server's own code keeps its type.
import { Schema, SchemaTransformation } from "effect";

/**
 * A list of names on the wire, `["*"]` for every one; in memory `all` (the literal the code
 * names every one by) or the list. A list naming `*` beside other names is refused.
 */
export function wildcardList<const A extends string>(all: A) {
  const Wire = Schema.Array(Schema.String).check(
    Schema.makeFilter((l: ReadonlyArray<string>) => !l.includes("*") || l.length === 1, { expected: 'a list of names, or ["*"] alone' }),
  );
  return Wire.pipe(
    Schema.decodeTo(
      Schema.Union([Schema.Literal(all), Schema.Array(Schema.String)]),
      SchemaTransformation.transform({
        decode: (l: ReadonlyArray<string>): A | ReadonlyArray<string> => (l.length === 1 && l[0] === "*" ? all : l),
        encode: (v: A | ReadonlyArray<string>): ReadonlyArray<string> => (v === all ? ["*"] : (v as ReadonlyArray<string>)),
      }),
    ),
  );
}
