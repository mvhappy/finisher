// Drift gate: regenerates the exported command registry with `fin schema --registry`, the
// declared outputs with `fin schema --outputs` and the command line's long flags with
// `fin schema --flags` (built by `cargo run --locked`) and fails if the committed
// packages/contracts/registry.json, fin-outputs.json or fin-flags.json differs (REGISTRY_DRIFT).
// None of the three reads fin-core's CLI_COMMANDS/CLI_FLAGS, which `pnpm regen` mirrors from
// registry.json and fin-flags.json (scripts/registries/fin-commands.mjs, arch D54 Task 6). Before the first public release a rename is a plain rename (arch D54, owner
// Q12), so a row of the fresh export with `aliases` fails (ALIAS_BEFORE_FIRST_RELEASE; the
// export is built without `test-hooks`, so the fixture never appears); #541 replaces this check
// with the release-tag rename gate.
//
// The bundled plugins carry no command aliases before the first public release either (#727,
// owner decision (c) on #550): a command of a `resources/plugins/bundled/*/finisher-plugin.json`
// with `aliases` fails (ALIAS_BEFORE_FIRST_RELEASE); test fixtures live elsewhere and are exempt.
// #541 removes both alias checks together.
//
// The untyped outputs only shrink (arch D54, #325 Task 3): an id in
// crates/fin/tests/data/untyped-outputs.txt that the merge base of the range did not list
// fails (UNTYPED_OUTPUT_ADDED: a new command declares its output). The range is
// `check-commit-messages.mjs`'s (`FIN_GATE_BASE`, else the integration branch); a base without
// the file passes. The history of the output schemas themselves (which changes are breaking)
// is #541's, with the rename gate (owner, Q12).
//
// The declared outputs keep the output conventions (#571; `output-conventions.mjs`: timestamps,
// warnings, union tags, one type per key, `session`), less the exceptions in
// scripts/output-conventions-allow.json, which only shrink like the untyped list
// (OUTPUT_CONVENTION_EXCEPTION_ADDED against the merge base; an entry new here passes only with
// an approval, `approved`, that `APPROVALS` lists, #740). Open objects, list elements and map
// values are judged in fin's outputs too (#740), and a stored type's reference (`x-stored`)
// resolves in the model contract, packages/core-types/schema/fin-core.schema.json.
//
// `--write` rewrites the three files instead. `--generator <script.mjs>` runs that script (with
// `registry`, `outputs` or `flags` as its argument) instead of cargo, and `--no-history` skips the
// merge-base check (the gate's own tests). `--locked` refuses a Cargo.lock that needs updating
// (a fresh machine may still fetch the locked crates).
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { range } from "./check-commit-messages.mjs";
import { conventions, exceptionsAdded } from "./output-conventions.mjs";
import { report, rootArg } from "./walk.mjs";

const FILES = { registry: "packages/contracts/registry.json", outputs: "packages/contracts/fin-outputs.json", flags: "packages/contracts/fin-flags.json" };
export const UNTYPED = "crates/fin/tests/data/untyped-outputs.txt";
export const CONVENTION_EXCEPTIONS = "scripts/output-conventions-allow.json";
/** The model contract: the stored types' definitions (`STORED_DEFS`, #740). */
export const MODELS = "packages/core-types/schema/fin-core.schema.json";

const ids = (text) =>
  new Set(
    text
      .split("\n")
      .map((l) => l.trim())
      .filter((l) => l !== "" && !l.startsWith("#")),
  );

/** The ids `after` lists that `before` did not (`undefined`: no such file). */
export function untypedAdded(before, after) {
  if (before === undefined || after === undefined) return [];
  const had = ids(before);
  return [...ids(after)].filter((id) => !had.has(id));
}

/** The fresh export of `kind` (`registry` or `outputs`), pretty-printed, or a finding. */
function generate(root, kind) {
  const gen = process.argv.indexOf("--generator");
  const [cmd, args] =
    gen === -1
      ? ["cargo", ["run", "--locked", "-q", "-p", "fin", "--", "schema", `--${kind}`]]
      : [process.execPath, [process.argv[gen + 1], kind]];
  const run = spawnSync(cmd, args, { cwd: root, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  if (run.status !== 0) return { finding: `REGISTRY_DRIFT: generation failed\n${run.stdout}${run.stderr}` };
  try {
    return { text: `${JSON.stringify(JSON.parse(run.stdout), null, 2)}\n` };
  } catch (e) {
    return { finding: `REGISTRY_DRIFT: fin schema --${kind} printed no JSON: ${e.message}` };
  }
}

function drift(root) {
  const fresh = {};
  for (const kind of Object.keys(FILES)) {
    const g = generate(root, kind);
    if (g.finding !== undefined) return [g.finding];
    fresh[kind] = g.text;
  }
  const aliased = (JSON.parse(fresh.registry).commands ?? []).filter((c) => Array.isArray(c.aliases) && c.aliases.length > 0);
  if (aliased.length > 0) {
    return aliased.map(
      (c) =>
        `ALIAS_BEFORE_FIRST_RELEASE: ${c.name} has aliases (${c.aliases.map((a) => a.name).join(", ")}); before the first public release a rename is a plain rename with no alias (#541)`,
    );
  }
  if (process.argv.includes("--write")) {
    for (const [kind, file] of Object.entries(FILES)) writeFileSync(join(root, file), fresh[kind]);
    return [];
  }
  const out = [];
  for (const [kind, file] of Object.entries(FILES)) {
    const committed = existsSync(join(root, file)) ? readFileSync(join(root, file), "utf8") : null;
    if (committed !== fresh[kind]) out.push(`REGISTRY_DRIFT: ${file} differs from \`fin schema --${kind}\`; run \`node scripts/check-registry.mjs --write\``);
  }
  return out;
}

export const BUNDLED = "resources/plugins/bundled";

/** A finding for each bundled plugin command with aliases (#727; removed with the one above under #541). */
export function bundledAliases(root) {
  const dir = join(root, BUNDLED);
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true })
    .filter((d) => d.isDirectory() && existsSync(join(dir, d.name, "finisher-plugin.json")))
    .flatMap((d) => {
      const m = JSON.parse(readFileSync(join(dir, d.name, "finisher-plugin.json"), "utf8"));
      return (m.contributes?.commands ?? [])
        .filter((c) => Array.isArray(c.aliases) && c.aliases.length > 0)
        .map(
          (c) =>
            `ALIAS_BEFORE_FIRST_RELEASE: bundled plugin ${m.id ?? d.name} command ${c.name} has aliases (${c.aliases.map((a) => a.name).join(", ")}); before the first public release a rename is a plain rename with no alias (#541)`,
        );
    });
}

function history(root) {
  const r = range(root);
  if (r.error !== undefined) return [`UNTYPED_OUTPUT_BASE_UNAVAILABLE: ${r.error}`];
  const mb = spawnSync("git", ["merge-base", r.base, r.head], { cwd: root, encoding: "utf8" });
  if (mb.status !== 0) return [`UNTYPED_OUTPUT_BASE_UNAVAILABLE: no merge base of ${r.base} and ${r.head}`];
  const base = spawnSync("git", ["show", `${mb.stdout.trim()}:${UNTYPED}`], { cwd: root, encoding: "utf8", maxBuffer: 1 << 26 });
  const before = base.status === 0 ? base.stdout : undefined;
  const after = existsSync(join(root, UNTYPED)) ? readFileSync(join(root, UNTYPED), "utf8") : undefined;
  const out = untypedAdded(before, after).map(
    (id) => `UNTYPED_OUTPUT_ADDED: ${id} is in ${UNTYPED} but was not at the merge base; a command declares its output (registry_output::output_of), the list only shrinks`,
  );
  const was = spawnSync("git", ["show", `${mb.stdout.trim()}:${CONVENTION_EXCEPTIONS}`], { cwd: root, encoding: "utf8", maxBuffer: 1 << 26 });
  const now = existsSync(join(root, CONVENTION_EXCEPTIONS)) ? readFileSync(join(root, CONVENTION_EXCEPTIONS), "utf8") : undefined;
  for (const e of exceptionsAdded(was.status === 0 ? was.stdout : undefined, now)) {
    out.push(`OUTPUT_CONVENTION_EXCEPTION_ADDED: ${e} is in ${CONVENTION_EXCEPTIONS} but was not at the merge base; keep the convention (agent spec §11.2), the list only shrinks`);
  }
  return out;
}

/** The committed outputs' convention findings (after `drift`, so they are the fresh export's). */
function kept(root) {
  const file = join(root, FILES.outputs);
  if (!existsSync(file)) return [];
  const exceptions = existsSync(join(root, CONVENTION_EXCEPTIONS)) ? JSON.parse(readFileSync(join(root, CONVENTION_EXCEPTIONS), "utf8")) : [];
  // A stored type's reference resolves in the model contract when the output lacks it (#740).
  const models = existsSync(join(root, MODELS)) ? (JSON.parse(readFileSync(join(root, MODELS), "utf8")).$defs ?? {}) : {};
  return conventions(JSON.parse(readFileSync(file, "utf8")).outputs ?? {}, { fin: true, exceptions, models });
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const drifted = drift(root);
  const findings = [...bundledAliases(root), ...drifted];
  if (drifted.length === 0) findings.push(...kept(root));
  if (!process.argv.includes("--no-history")) findings.push(...history(root));
  report(findings);
}
