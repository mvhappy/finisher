// check-i18n.mjs, the rules about keys: a key used but absent from the source catalogue
// (I18N_KEY_MISSING), arguments that differ from the message's (I18N_ARGUMENTS), and a key the
// catalogue has that no product source names (I18N_KEY_UNUSED).
//
// A first-party message is asked for with `t("<key>", { arguments })`, called by that name on
// anything (`t`, `i18n.t`). The gate reads what is written: a key in a variable, and arguments
// that are not an object written at the call, are the type checker's (the generated `Messages`).
// A key counts as used when product source writes it whole as a string, in a call or in a table.
import { calleeName, nameOf, textOf, unwrap, walk } from "./source.mjs";

/**
 * What a file's tree says about keys: `calls`, each `{ at, line, key, given }` (`given` is the
 * sorted names of the arguments, or null when they cannot be read), and `written`, every whole
 * string of the file.
 */
export function keyUses(ast) {
  const calls = [];
  const written = new Set();
  walk(ast, (node) => {
    const text = textOf(node);
    if (text !== undefined) written.add(text);
    if ((node.type !== "CallExpression" && node.type !== "OptionalCallExpression") || calleeName(node) !== "t") return;
    const key = textOf(unwrap(node.arguments[0]));
    if (key === undefined) return;
    calls.push({ at: node.start, line: node.loc.start.line, key, given: argumentsGiven(node.arguments[1]) });
  });
  return { calls, written };
}

function argumentsGiven(argument) {
  const node = unwrap(argument);
  if (node === null || node === undefined) return [];
  if (node.type !== "ObjectExpression") return null;
  const names = node.properties.map((p) => (p.type === "ObjectProperty" || p.type === "ObjectMethod" ? nameOf(p.key, p.computed) : undefined));
  return names.includes(undefined) ? null : names.sort();
}

/** `{ a, b }`, or `none`. */
export const listed = (names) => (names.length === 0 ? "none" : `{ ${names.join(", ")} }`);

/** The findings of a file's calls against the source catalogue: `declared(key)` is the names its message takes, sorted. */
export function callFindings(calls, source, declared) {
  const out = [];
  for (const { at, line, key, given } of calls) {
    if (!Object.hasOwn(source, key)) out.push({ at, line, rule: "I18N_KEY_MISSING", what: `${JSON.stringify(key)} is not in the catalogue` });
    else if (given !== null && given.join("\n") !== declared(key).join("\n")) {
      out.push({ at, line, rule: "I18N_ARGUMENTS", what: `${JSON.stringify(key)} takes ${listed(declared(key))}, given ${listed(given)}` });
    }
  }
  return out;
}
