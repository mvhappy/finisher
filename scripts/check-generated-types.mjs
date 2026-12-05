// Drift gate: regenerates @finisher/core-types into a temp dir and fails if the committed
// schema, the generated TypeScript or the contracts' generated Effect schemas differ, and
// regenerates the eval harness's `eval-types.ts` (`packages/eval`, sp7h Task 1) and the error
// catalogue's `errors.json`, `generated/errors.ts` and `generated/error-class.ts`
// (`packages/contracts`, arch D51, #323) the same way, and the message keys and source messages of
// `packages/i18n` from its English catalogue (sp9 Task 3), and the contracts' page-safe files
// (`packages/contracts/src/page/generated`, sp9 Task 5) from its schemas and rules
// (GENERATED_TYPES_DRIFT). Needs no network.
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { report, rootArg } from "./walk.mjs";

const FILES = [
  "packages/core-types/schema/fin-core.schema.json",
  "packages/core-types/src/generated/index.ts",
  "packages/contracts/src/generated/schemas.ts",
  "packages/plugin-sdk/src/generated/model.ts",
];

/** Each generator, the package it writes into (`--out <tmp>/<package>`) and the files it owns. */
const GENERATORS = [
  { script: "packages/core-types/scripts/generate.mjs", out: "packages/core-types", files: FILES, hint: "pnpm --filter @finisher/core-types generate" },
  // sp7h Task 1: the eval harness's types, from fin-eval's Rust types.
  { script: "packages/eval/scripts/generate.mjs", out: "packages/eval", files: ["packages/eval/src/generated/eval-types.ts"], hint: "pnpm --filter @finisher/eval generate" },
  // Arch D51 (#323): the error catalogue, from fin-errors' rows.
  {
    script: "packages/core-types/scripts/generate-errors.mjs",
    out: "packages/contracts",
    files: ["packages/contracts/errors.json", "packages/contracts/src/generated/errors.ts", "packages/contracts/src/generated/error-class.ts", "packages/preview/src/generated/error-class.ts"],
    hint: "pnpm --filter @finisher/core-types generate:errors",
  },
  // sp9 Task 3: the first-party message keys with their arguments, and the source messages the bundle loads, from messages/en/<area>.json.
  { script: "packages/i18n/scripts/generate.mjs", out: "packages/i18n", files: ["packages/i18n/src/generated/keys.ts", "packages/i18n/src/generated/source.ts"], hint: "pnpm --filter @finisher/i18n generate" },
  // sp9 Task 5: the contracts' page-safe types and tables, from its schemas and rules.
  {
    script: "packages/contracts/scripts/generate-page.mjs",
    out: "packages/contracts",
    files: [
      "packages/contracts/src/page/generated/rpc.ts",
      "packages/contracts/src/page/generated/rules.ts",
      "packages/contracts/src/page/generated/kinds.ts",
      "packages/contracts/src/page/generated/client-context.ts",
      "packages/contracts/src/page/generated/error-details.ts",
      "packages/contracts/src/page/generated/kept-answers.ts",
    ],
    hint: "pnpm regen",
  },
];

const root = rootArg();
const tmp = mkdtempSync(join(tmpdir(), "fin-types-"));
try {
  const violations = [];
  for (const g of GENERATORS) {
    const run = spawnSync(process.execPath, [join(root, g.script), "--out", join(tmp, g.out)], { cwd: root, encoding: "utf8" });
    if (run.status !== 0) {
      violations.push(`GENERATED_TYPES_DRIFT: generation failed (${g.script})\n${run.stdout}${run.stderr}`);
      continue;
    }
    for (const file of g.files) {
      const committed = existsSync(join(root, file)) ? readFileSync(join(root, file), "utf8") : null;
      if (committed !== readFileSync(join(tmp, file), "utf8")) {
        violations.push(`GENERATED_TYPES_DRIFT: ${file} differs from its generator's output; run \`${g.hint}\``);
      }
    }
  }
  report(violations);
} finally {
  rmSync(tmp, { recursive: true, force: true });
}
