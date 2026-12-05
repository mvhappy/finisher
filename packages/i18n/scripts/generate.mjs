// Regenerates src/generated/keys.ts from the source-language catalogue, messages/en/<area>.json:
// the union of first-party message keys and the arguments each message takes. Fails on a key in
// two area files, an entry without a message or a description, and a message that is not ICU.
// `--out <dir>` writes under <dir> instead of the package, for the drift gate
// (`scripts/check-generated-types.mjs`). Deterministic; needs no network and no build.
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { argumentsOf, mergeAreas } from "../src/catalogue.ts";

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const i = process.argv.indexOf("--out");
const out = i === -1 ? pkg : resolve(process.argv[i + 1]);

/** The TypeScript type of each kind of argument. */
const TYPES = { number: "number", date: "Date | number", select: "string", text: "string | number" };

try {
  const dir = join(pkg, "messages/en");
  const areas = Object.fromEntries(
    readdirSync(dir)
      .filter((name) => name.endsWith(".json"))
      .map((name) => [`messages/en/${name}`, JSON.parse(readFileSync(join(dir, name), "utf8"))]),
  );
  const rows = Object.entries(mergeAreas(areas))
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([key, message]) => {
      let args;
      try {
        args = Object.entries(argumentsOf(message));
      } catch (e) {
        throw new Error(`I18N_BAD_MESSAGE "${key}": ${e.message}`);
      }
      const type = args.length === 0 ? "null" : `{ ${args.map(([name, kind]) => `${JSON.stringify(name)}: ${TYPES[kind]}`).join("; ")} }`;
      return `  ${JSON.stringify(key)}: ${type};\n`;
    });
  const ts = `// Generated from messages/en/*.json by packages/i18n/scripts/generate.mjs.
// Do not edit by hand: change the catalogue and run \`pnpm regen\`.

/** Every first-party message key with the arguments its message takes (\`null\`: none). */
export interface Messages {
${rows.join("")}}

export type MessageKey = keyof Messages;
`;
  mkdirSync(join(out, "src/generated"), { recursive: true });
  writeFileSync(join(out, "src/generated/keys.ts"), ts);
} catch (e) {
  console.error(e.message);
  process.exit(1);
}
