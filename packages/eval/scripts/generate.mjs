// Regenerates src/generated/eval-types.ts from the JSON Schema of the fin-eval types `examples/export_eval_schema.rs` lists
// (`cargo run -p fin-eval --example export_eval_schema`). `--out <dir>` writes under <dir> instead of
// the package, for the drift gate (`scripts/check-generated-types.mjs`).
// Deterministic: no timestamps, fixed banner. Needs no network.
import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { compile } from "json-schema-to-typescript";

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repo = resolve(pkg, "../..");
const i = process.argv.indexOf("--out");
const out = i === -1 ? pkg : resolve(process.argv[i + 1]);

const cargo = spawnSync("cargo", ["run", "-q", "-p", "fin-eval", "--example", "export_eval_schema"], {
  cwd: repo,
  encoding: "utf8",
  maxBuffer: 64 * 1024 * 1024,
});
if (cargo.status !== 0) {
  process.stderr.write(cargo.stderr);
  process.exit(cargo.status ?? 1);
}

const banner =
  "/* eslint-disable */\n/**\n * Generated from the JSON Schema of the fin-eval types crates/fin-eval/examples/export_eval_schema.rs lists, by scripts/generate.mjs.\n * Do not edit by hand: change the Rust types and run `pnpm --filter @finisher/eval generate`.\n */";
const ts = await compile(JSON.parse(cargo.stdout), "FinEval", {
  bannerComment: banner,
  unreachableDefinitions: true,
  additionalProperties: false,
  cwd: pkg,
});

mkdirSync(join(out, "src/generated"), { recursive: true });
writeFileSync(join(out, "src/generated/eval-types.ts"), ts);
