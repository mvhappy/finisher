// Builds `dist/plugin.mjs` (the manifest's `runtime.main`): `src/plugin.ts` and the SDK joined into
// one ES module (`dist/` is git-ignored; `tests/profile_file.rs` runs this before the profile).
//   node crates/fin-plugin-test/tests/fixtures/ts-file-bad/build.mjs
import { fileURLToPath } from "node:url";
import { bundle } from "../../../../../packages/plugin-sdk/tools/bundle.mjs";

const here = (p) => fileURLToPath(new URL(p, import.meta.url));

bundle({
  entry: here("./src/plugin.ts"),
  outfile: here("./dist/plugin.mjs"),
  aliases: { "@finisher/plugin-sdk": here("../../../../../packages/plugin-sdk/src/index.ts") },
});
