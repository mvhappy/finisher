// Drift gate: regenerates the exported command registry with `fin schema --registry` and the
// declared outputs with `fin schema --outputs` (built by `cargo run --locked`) and fails if the
// committed packages/contracts/registry.json or packages/contracts/fin-outputs.json differs
// (REGISTRY_DRIFT). Before the first public release a rename is a plain rename (arch D54, owner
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
// `--write` rewrites both files instead. `--generator <script.mjs>` runs that script (with
// `registry` or `outputs` as its argument) instead of cargo, and `--no-history` skips the
// merge-base check (the gate's own tests). `--locked` refuses a Cargo.lock that needs updating
// (a fresh machine may still fetch the locked crates).
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { range } from "./check-commit-messages.mjs";
import { report, rootArg } from "./walk.mjs";

const FILES = { registry: "packages/contracts/registry.json", outputs: "packages/contracts/fin-outputs.json" };
export const UNTYPED = "crates/fin/tests/data/untyped-outputs.txt";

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
  return untypedAdded(before, after).map(
    (id) => `UNTYPED_OUTPUT_ADDED: ${id} is in ${UNTYPED} but was not at the merge base; a command declares its output (registry_output::output_of), the list only shrinks`,
  );
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const findings = [...bundledAliases(root), ...drift(root)];
  if (!process.argv.includes("--no-history")) findings.push(...history(root));
  report(findings);
}
