// Builds `dist/plugin.mjs` (the manifest's `runtime.main`): `src/plugin.ts` and the SDK joined into
// one ES module (`dist/` is git-ignored; tests run this before the profile). Written atomically
// via a temp file + rename so concurrent test binaries never observe a half-written bundle.
//   node crates/fin-plugin-test/tests/fixtures/ts-ui/build.mjs
import { mkdirSync, renameSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { bundle } from "../../../../../packages/plugin-sdk/tools/bundle.mjs";

const here = (p) => fileURLToPath(new URL(p, import.meta.url));
const outfile = here("./dist/plugin.mjs");
const code = bundle({
  entry: here("./src/plugin.ts"),
  aliases: { "@finisher/plugin-sdk": here("../../../../../packages/plugin-sdk/src/index.ts") },
});
mkdirSync(dirname(outfile), { recursive: true });
const tmp = `${outfile}.${process.pid}.${Math.random().toString(36).slice(2)}.tmp`;
writeFileSync(tmp, code);
renameSync(tmp, outfile);
