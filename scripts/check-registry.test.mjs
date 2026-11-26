import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";
import { bundledAliases, untypedAdded } from "./check-registry.mjs";

// The generator prints the registry for `registry`, the outputs for `outputs` and the flags for
// `flags`.
const OUTPUTS = { version: 1, outputs: { a: { type: "object", properties: { n: { type: "integer" } } } } };
const FLAGS = { version: 1, flags: ["dry-run", "project"] };
const generatorOf = (registry, outputs = OUTPUTS) =>
  `const a = process.argv[2]; process.stdout.write(a === "outputs" ? ${JSON.stringify(JSON.stringify(outputs))} : a === "flags" ? ${JSON.stringify(JSON.stringify(FLAGS))} : ${JSON.stringify(JSON.stringify(registry))});`;
const generator = generatorOf({ version: 1, commands: [{ name: "a" }] });
const pretty = (v) => `${JSON.stringify(v, null, 2)}\n`;
const freshOutputs = pretty(OUTPUTS);
const freshFlags = pretty(FLAGS);
const files = (committed, outputs = freshOutputs, flags = freshFlags) => ({
  "gen.mjs": generator,
  "packages/contracts/registry.json": committed,
  "packages/contracts/fin-outputs.json": outputs,
  "packages/contracts/fin-flags.json": flags,
});
const fresh = pretty({ version: 1, commands: [{ name: "a" }] });
// The history check (`UNTYPED_OUTPUT_ADDED`) needs git; these fixtures have none.
const gate = (root, ...extra) => runGate("./check-registry.mjs", ["--root", root, "--generator", `${root}/gen.mjs`, "--no-history", ...extra]);

test("a registry that matches the generated one passes", () => {
  const r = gate(fixtureRoot(files(fresh)));
  assert.equal(r.code, 0, r.out);
});

test("a changed registry is drift", () => {
  const r = gate(fixtureRoot(files(fresh.replace('"a"', '"b"'))));
  assert.equal(r.code, 1);
  assert.match(r.out, /REGISTRY_DRIFT: packages\/contracts\/registry\.json/);
});

test("a missing registry is drift", () => {
  const r = gate(fixtureRoot({ "gen.mjs": generator, "packages/contracts/fin-outputs.json": freshOutputs, "packages/contracts/fin-flags.json": freshFlags }));
  assert.equal(r.code, 1);
});

test("--write regenerates it", () => {
  const root = fixtureRoot(files("{}\n", "{}\n", "{}\n"));
  assert.equal(gate(root, "--write").code, 0);
  assert.equal(gate(root).code, 0);
  assert.equal(readFileSync(join(root, "packages/contracts/fin-outputs.json"), "utf8"), freshOutputs);
  assert.equal(readFileSync(join(root, "packages/contracts/fin-flags.json"), "utf8"), freshFlags);
});

test("changed flags are drift, naming fin-flags.json", () => {
  const r = gate(fixtureRoot(files(fresh, freshOutputs, freshFlags.replace('"project"', '"projects"'))));
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGISTRY_DRIFT: packages\/contracts\/fin-flags\.json differs from `fin schema --flags`/);
  assert.doesNotMatch(r.out, /registry\.json differs|fin-outputs\.json differs/);
});

test("missing flags are drift", () => {
  const r = gate(fixtureRoot({ "gen.mjs": generator, "packages/contracts/registry.json": fresh, "packages/contracts/fin-outputs.json": freshOutputs }));
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /fin-flags\.json/);
});

test("changed outputs are drift, naming fin-outputs.json", () => {
  const r = gate(fixtureRoot(files(fresh, freshOutputs.replace('"object"', '"array"'))));
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /REGISTRY_DRIFT: packages\/contracts\/fin-outputs\.json differs from `fin schema --outputs`/);
  assert.doesNotMatch(r.out, /registry\.json differs/);
});

test("missing outputs are drift", () => {
  const r = gate(fixtureRoot({ "gen.mjs": generator, "packages/contracts/registry.json": fresh, "packages/contracts/fin-flags.json": freshFlags }));
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /fin-outputs\.json/);
});

test("the untyped list only shrinks: an id the base did not list is added", () => {
  assert.deepEqual(untypedAdded(undefined, "a\nb\n"), []);
  assert.deepEqual(untypedAdded("a\nb\n", "a\nb\n"), []);
  assert.deepEqual(untypedAdded("a\nb\n", "a\n"), []);
  assert.deepEqual(untypedAdded("# note\na\n", "a\nc\n\n# c is new\n"), ["c"]);
  assert.deepEqual(untypedAdded("a\n", undefined), []);
});

const UNTYPED = "crates/fin/tests/data/untyped-outputs.txt";
const git = (root, ...args) => {
  const r = spawnSync("git", args, { cwd: root, encoding: "utf8" });
  assert.equal(r.status, 0, `git ${args.join(" ")}: ${r.stderr}`);
  return r.stdout.trim();
};

/** A repository whose base commit lists `a`; the working tree lists `later`. */
function history(later) {
  const root = fixtureRoot({ ...files(fresh), [UNTYPED]: "a\n" });
  git(root, "init", "-q", "-b", "main");
  git(root, "-c", "user.name=t", "-c", "user.email=t@example.invalid", "add", ".");
  git(root, "-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "chore: base");
  const base = git(root, "rev-parse", "HEAD");
  writeFileSync(join(root, UNTYPED), later);
  const script = fileURLToPath(new URL("./check-registry.mjs", import.meta.url));
  const r = spawnSync(process.execPath, [script, "--root", root, "--generator", `${root}/gen.mjs`], {
    encoding: "utf8",
    env: { ...process.env, FIN_GATE_BASE: base, FIN_GATE_HEAD: "" },
  });
  return { code: r.status, out: r.stdout + r.stderr };
}

test("UNTYPED_OUTPUT_ADDED: an id added to the untyped list since the merge base fails", () => {
  const r = history("a\nb\n");
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /UNTYPED_OUTPUT_ADDED: b /);
});

test("a shrinking untyped list passes the history check", () => {
  const r = history("");
  assert.equal(r.code, 0, r.out);
});

test("the gate builds fin from the lockfile", async () => {
  const { readFileSync } = await import("node:fs");
  const src = readFileSync(new URL("./check-registry.mjs", import.meta.url), "utf8");
  assert.match(src, /\["run", "--locked", "-q", "-p", "fin"/);
});

test("an alias before the first public release fails, naming the command", () => {
  const rows = [{ name: "a", id: "a" }, { name: "b", id: "b", aliases: [{ name: "c", state: "live" }] }];
  const committed = pretty({ version: 1, commands: rows });
  const root = fixtureRoot({ ...files(committed), "gen.mjs": generatorOf({ version: 1, commands: rows }) });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /ALIAS_BEFORE_FIRST_RELEASE: b has aliases \(c\)/);
  assert.doesNotMatch(r.out, /REGISTRY_DRIFT/);
  // `--write` refuses it too, and leaves the committed file as it was.
  const w = gate(root, "--write");
  assert.equal(w.code, 1, w.out);
  assert.match(w.out, /ALIAS_BEFORE_FIRST_RELEASE/);
});

test("rows without aliases pass the alias check", () => {
  const rows = [{ name: "a", id: "a", aliases: [] }];
  const committed = pretty({ version: 1, commands: rows });
  const r = gate(fixtureRoot({ ...files(committed), "gen.mjs": generatorOf({ version: 1, commands: rows }) }));
  assert.equal(r.code, 0, r.out);
});

test("an output that breaks a convention fails, naming the output and the key (#571)", () => {
  const outputs = { version: 1, outputs: { "agent.wait": { type: "object", properties: { child: { type: "string" }, doneAt: { type: "integer" } } } } };
  const root = fixtureRoot({
    "gen.mjs": generatorOf({ version: 1, commands: [{ name: "a" }] }, outputs),
    "packages/contracts/registry.json": fresh,
    "packages/contracts/fin-flags.json": freshFlags,
    "packages/contracts/fin-outputs.json": pretty(outputs),
    "scripts/output-conventions-allow.json": "[]\n",
  });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /OUTPUT_SESSION_KEY: agent\.wait: child: /);
  assert.match(r.out, /OUTPUT_TIMESTAMP: agent\.wait: doneAt: /);
  writeFileSync(join(root, "scripts/output-conventions-allow.json"), JSON.stringify([{ rule: "OUTPUT_SESSION_KEY", key: "child", at: ["agent.wait child"] }, { rule: "OUTPUT_TIMESTAMP", key: "doneAt", at: ["agent.wait doneAt"] }]));
  assert.equal(gate(root).code, 0);
});

test("a bundled plugin command with aliases fails before the first public release (#727)", () => {
  const manifest = (aliases) => JSON.stringify({ id: "@finisher/tool", contributes: { commands: [{ name: "tidy", ...(aliases === undefined ? {} : { aliases }) }] } });
  const at = "resources/plugins/bundled/tool/finisher-plugin.json";
  const bad = gate(fixtureRoot({ ...files(fresh), [at]: manifest([{ name: "clean", state: "live" }]) }));
  assert.equal(bad.code, 1, bad.out);
  assert.match(bad.out, /ALIAS_BEFORE_FIRST_RELEASE: bundled plugin @finisher\/tool command tidy has aliases \(clean\)/);
  const ok = gate(fixtureRoot({ ...files(fresh), [at]: manifest(undefined), "test/fixtures/x/finisher-plugin.json": manifest([{ name: "clean", state: "live" }]) }));
  assert.equal(ok.code, 0, ok.out);
});

test("the real bundled plugins carry no aliases (#727)", () => {
  assert.deepEqual(bundledAliases(fileURLToPath(new URL("..", import.meta.url))), []);
});
