// Regenerates, from the source-language catalogue messages/en/<area>.json:
//   src/generated/keys.ts    the union of first-party message keys and the arguments each takes;
//   src/generated/source.ts  the messages the bundle loads, without the translators' descriptions.
// Fails on a key in two area files, an entry without a message or a description, and a message
// that is not ICU. `--out <dir>` writes under <dir> instead of the package, for the drift gate
// (`scripts/check-generated-types.mjs`). Deterministic; needs no network, no build and no bundler.
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { argumentsOf, mergeAreas } from "@finisher/i18n/core";

/** The TypeScript type of each kind of argument. */
const TYPES = { number: "number", date: "Date | number", select: "string", text: "string | number" };

const HEADER = `// Generated from messages/en/*.json by packages/i18n/scripts/generate.mjs.
// Do not edit by hand: change the catalogue and run \`pnpm regen\`.
`;

/**
 * The generated files, by path in the package, from the area files by name. Throws by name on what
 * a catalogue may not hold. The description rule lives here, not in the running app: descriptions
 * are for translators and never ship.
 */
export function generate(areas) {
  const messages = Object.entries(mergeAreas(areas)).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
  const from = new Map();
  for (const name of Object.keys(areas).sort()) {
    for (const [key, entry] of Object.entries(areas[name])) {
      if (typeof entry.description !== "string" || entry.description.trim() === "") throw new Error(`I18N_NO_DESCRIPTION "${key}": ${name}`);
      from.set(key, name);
    }
  }
  const types = messages.map(([key, message]) => {
    let args;
    try {
      args = Object.entries(argumentsOf(message));
    } catch (e) {
      throw new Error(`I18N_BAD_MESSAGE "${key}" (${from.get(key)}): ${e.message}`);
    }
    const type = args.length === 0 ? "null" : `{ ${args.map(([name, kind]) => `${JSON.stringify(name)}: ${TYPES[kind]}`).join("; ")} }`;
    return `  ${JSON.stringify(key)}: ${type};\n`;
  });
  return {
    "src/generated/keys.ts": `${HEADER}
/** Every first-party message key with the arguments its message takes (\`null\`: none). */
export interface Messages {
${types.join("")}}

export type MessageKey = keyof Messages;
`,
    "src/generated/source.ts": `${HEADER}
import type { MessageKey } from "./keys.ts";

/** The source-language messages, key to ICU message. Their descriptions stay in the area files. */
export const SOURCE_MESSAGES: Readonly<Record<MessageKey, string>> = {
${messages.map(([key, message]) => `  ${JSON.stringify(key)}: ${JSON.stringify(message)},\n`).join("")}};
`,
  };
}

if (import.meta.main) {
  const pkg = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const i = process.argv.indexOf("--out");
  const out = i === -1 ? pkg : resolve(process.argv[i + 1]);
  try {
    const dir = join(pkg, "messages/en");
    const areas = Object.fromEntries(
      readdirSync(dir)
        .filter((name) => name.endsWith(".json"))
        .map((name) => [`messages/en/${name}`, JSON.parse(readFileSync(join(dir, name), "utf8"))]),
    );
    for (const [path, text] of Object.entries(generate(areas))) {
      mkdirSync(dirname(join(out, path)), { recursive: true });
      writeFileSync(join(out, path), text);
    }
  } catch (e) {
    console.error(e.message);
    process.exit(1);
  }
}
