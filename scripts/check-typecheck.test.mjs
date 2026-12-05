import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { cpSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const PROJECTS = ["apps/finisherd", "packages/contracts", "packages/core-types", "packages/fin-node", "packages/plugin-sdk"];
const WORKSPACE = 'packages:\n  - "packages/*"\n  - "apps/*"\n';
const tsconfig = JSON.stringify({ compilerOptions: { strict: true, noEmit: true, module: "NodeNext", moduleResolution: "NodeNext" }, include: ["src"] });
const files = (broken, projects = PROJECTS) => ({
  "pnpm-workspace.yaml": WORKSPACE,
  ...Object.fromEntries(
    projects.flatMap((p) => [
      [`${p}/package.json`, "{}"],
      [`${p}/tsconfig.json`, tsconfig],
      [`${p}/src/a.ts`, p === broken ? 'export const a: number = "not a number";\n' : "export const a: number = 1;\n"],
    ]),
  ),
});
const gate = (root) => runGate("./check-typecheck.mjs", ["--root", root]);

test("projects that typecheck pass", () => {
  const r = gate(fixtureRoot(files()));
  assert.equal(r.code, 0, r.out);
});

test("a seeded type error fails, naming the project", () => {
  const r = gate(fixtureRoot(files("packages/contracts")));
  assert.equal(r.code, 1);
  assert.match(r.out, /TYPECHECK_FAILED: packages\/contracts/);
  assert.match(r.out, /TS2322/);
  assert.doesNotMatch(r.out, /TYPECHECK_FAILED: apps\/finisherd/);
});

test("a package the workspace gained is checked without editing the gate", () => {
  const r = gate(fixtureRoot(files("packages/brand-new", [...PROJECTS, "packages/brand-new"])));
  assert.equal(r.code, 1);
  assert.match(r.out, /TYPECHECK_FAILED: packages\/brand-new/);
});

test("a project without tsconfig.json fails", () => {
  const f = files();
  delete f["packages/fin-node/tsconfig.json"];
  const r = gate(fixtureRoot(f));
  assert.equal(r.code, 1);
  assert.match(r.out, /TYPECHECK_FAILED: packages\/fin-node\/tsconfig\.json is missing/);
});

test("a workspace that lists no package fails", () => {
  const r = gate(fixtureRoot({ "pnpm-workspace.yaml": WORKSPACE }));
  assert.equal(r.code, 1);
  assert.match(r.out, /TYPECHECK_FAILED: pnpm-workspace\.yaml lists no package/);
});

test("a comment between the list items does not end the list", () => {
  const f = files("apps/late");
  f["pnpm-workspace.yaml"] = 'packages:\n  - "packages/*"\n# the apps\n\n  - "apps/*"\n';
  for (const [k, v] of Object.entries(files("apps/late", ["apps/late"]))) if (k !== "pnpm-workspace.yaml") f[k] = v;
  const r = gate(fixtureRoot(f));
  assert.equal(r.code, 1);
  assert.match(r.out, /TYPECHECK_FAILED: apps\/late/);
});

test("a package's other tsconfig.*.json is checked too, naming the config", () => {
  const f = files();
  f["packages/contracts/tsconfig.harness.json"] = JSON.stringify({ extends: "./tsconfig.json", include: ["harness"] });
  f["packages/contracts/harness/h.ts"] = 'export const h: number = "not a number";\n';
  const r = gate(fixtureRoot(f));
  assert.equal(r.code, 1);
  assert.match(r.out, /TYPECHECK_FAILED: packages\/contracts\/tsconfig\.harness\.json/);
  assert.match(r.out, /TS2322/);
  f["packages/contracts/harness/h.ts"] = "export const h: number = 1;\n";
  assert.equal(gate(fixtureRoot(f)).code, 0);
});

test("in a git root only tracked tsconfig.*.json are checked, not a local one (#630)", () => {
  const f = files();
  f["packages/contracts/tsconfig.local.json"] = JSON.stringify({ extends: "./tsconfig.json", include: ["local"] });
  f["packages/contracts/local/l.ts"] = 'export const l: number = "not a number";\n';
  const root = fixtureRoot(f);
  const git = (...args) => assert.equal(spawnSync("git", ["-C", root, ...args], { encoding: "utf8" }).status, 0);
  git("init", "-q");
  git("add", "--", ".", ":!packages/contracts/tsconfig.local.json");
  const r = gate(root);
  assert.equal(r.code, 0, r.out);
  git("add", "--", "packages/contracts/tsconfig.local.json");
  const tracked = gate(root);
  assert.equal(tracked.code, 1);
  assert.match(tracked.out, /TYPECHECK_FAILED: packages\/contracts\/tsconfig\.local\.json/);
});

test("a root untracked inside another repo's tree lists its configs from the directory (#630)", () => {
  const f = files();
  f["packages/contracts/tsconfig.harness.json"] = JSON.stringify({ extends: "./tsconfig.json", include: ["harness"] });
  f["packages/contracts/harness/h.ts"] = 'export const h: number = "not a number";\n';
  const outer = fixtureRoot({ "README.md": "outer\n" });
  assert.equal(spawnSync("git", ["-C", outer, "init", "-q"], { encoding: "utf8" }).status, 0);
  const root = join(outer, "inner");
  cpSync(fixtureRoot(f), root, { recursive: true });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /TYPECHECK_FAILED: packages\/contracts\/tsconfig\.harness\.json/);
});

test("short of memory, tsc runs single-threaded, notes it once and still fails a seeded error", () => {
  const r = runGate("./check-typecheck.mjs", ["--root", fixtureRoot(files("packages/contracts"))], { env: { ...process.env, FIN_TYPECHECK_MIN_FREE_GIB: "100000" } });
  assert.equal(r.code, 1);
  assert.match(r.out, /TYPECHECK_FAILED: packages\/contracts/);
  assert.match(r.out, /TS2322/);
  assert.match(r.out, /typecheck: apps\/finisherd: single-threaded, [\d.]+ GiB free < 100000\n(?![^]*single-threaded)/);
});

test("a slow run prints its time and free memory", () => {
  const r = runGate("./check-typecheck.mjs", ["--root", fixtureRoot(files())], { env: { ...process.env, FIN_TYPECHECK_MIN_FREE_GIB: "0", FIN_TYPECHECK_SLOW_S: "0" } });
  assert.equal(r.code, 0, r.out);
  assert.match(r.out, /typecheck: apps\/finisherd: slow: \d+ s, free [\d.]+ -> [\d.]+ GiB; default threads/);
});

test("a type error in a .tsx of the client and desktop packages fails, naming the file", () => {
  const jsx = JSON.stringify({ compilerOptions: { strict: true, noEmit: true, module: "ESNext", moduleResolution: "Bundler", jsx: "preserve" }, include: ["src"] });
  const client = ["apps/client", "apps/desktop", "packages/client-core"];
  const f = files(undefined, client);
  for (const p of client) {
    f[`${p}/tsconfig.json`] = jsx;
    f[`${p}/src/View.tsx`] = 'export const width: number = "wide";\n';
  }
  const r = gate(fixtureRoot(f));
  assert.equal(r.code, 1);
  for (const p of client) {
    assert.match(r.out, new RegExp(`TYPECHECK_FAILED: ${p}\\n`));
    assert.match(r.out, new RegExp(`${p}/src/View\\.tsx\\(1,14\\): error TS2322`));
  }
});
