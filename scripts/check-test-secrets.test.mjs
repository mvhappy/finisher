import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { check, checked, launchSites, pinned, pinSites } from "./check-test-secrets.mjs";

test("pinSites: only pins nothing after them can override", () => {
  assert.equal(pinSites('const e = { ...process.env, FIN_SECRETS: "file" };').length, 1);
  assert.equal(pinSites('env: { ...process.env, ...extra, FIN_SECRETS: "file", FIN_X: "1" }').length, 1, "a plain property after it cannot override it");
  assert.equal(pinSites('env: { FIN_SECRETS: "file", ...process.env }').length, 0, "a later spread overrides it");
  assert.equal(pinSites('process.env.FIN_SECRETS = "file";').length, 1);
  assert.equal(pinSites('process.env.FIN_SECRETS ??= "file";').length, 0, "a caller's auto would win");
  assert.equal(pinSites('Command::new("node").env("FIN_SECRETS", "file").stdin(Stdio::null()).spawn()').length, 1);
  assert.equal(pinSites('Command::new("node").env("FIN_SECRETS", "file").envs(self.env.iter()).spawn()').length, 0, "a later .envs overrides it");
  assert.equal(pinSites('// env: { FIN_SECRETS: "file" }').length, 0);
  assert.equal(pinSites('{ FIN_SECRETS: "auto" }').length, 0);
});

test("launchSites: spawns of finisherd's entry, in-process serve; not other spawns or plain imports", () => {
  const two = 'const MAIN = join(ROOT, "apps", "finisherd", "src", "main.ts");\nspawn(process.execPath, [MAIN, "a"], { env: { ...process.env, FIN_SECRETS: "file" } });\nspawnSync(process.execPath, [MAIN, "b"], { env: process.env });\nspawn("git", ["status"]);';
  assert.equal(launchSites(two).length, 2);
  assert.deepEqual(launchSites(two).map((s) => pinned(two, s)), [true, false], "each launch needs its own pin");
  assert.equal(launchSites('import { join } from "node:path";\nconst p = "apps/finisherd/src/main.ts";').length, 0, "a path and an import start nothing");
  assert.equal(launchSites('let frame = json!({ "location": "apps/finisherd/src/main.ts:12" }); Command::new("x").spawn();').length, 0);
  assert.equal(launchSites('const { serve } = await import(src("main.ts"));').length, 1);
  assert.equal(launchSites('let c = Command::new("node").arg(&self.script).arg("--server-data").env("FIN_SECRETS", "file").spawn();').length, 1);
});

test("pinned: an env resolved through a const, the last spread of a pinning constant, or a pinning function", () => {
  const evalLike = 'const EVAL_SERVER_ENV = { FIN_DIAGNOSTICS: "off", FIN_SECRETS: "file" };\nconst [cmd, args] = lib.serverCommand(sd);\nconst env = withoutApiKeys({ ...process.env, ...o.env, ...EVAL_SERVER_ENV });\nconst child = spawn(cmd, args, { cwd: REPO, env, detached: win });';
  assert.deepEqual(launchSites(evalLike).map((s) => pinned(evalLike, s)), [true]);
  const overridden = evalLike.replace("...o.env, ...EVAL_SERVER_ENV", "...EVAL_SERVER_ENV, ...o.env");
  assert.deepEqual(launchSites(overridden).map((s) => pinned(overridden, s)), [false], "the pinning constant must be spread last");
  const libLike = 'export function serverEnv(env = {}, base = process.env) {\n  return { ...base, ...env, FIN_SECRETS: "file" };\n}\nconst [cmd, args] = serverCommand(sd);\nconst child = spawn(cmd, args, { env: serverEnv(env) });';
  assert.deepEqual(launchSites(libLike).map((s) => pinned(libLike, s)), [true]);
  // A parameter that shares the name of a `serverCommand` binding elsewhere in the file is not finisherd.
  const generic = `function run(cmd, args, options) {\n  return spawnSync(cmd, args, options);\n}\n${libLike}`;
  assert.equal(launchSites(generic).length, 1);
});

test("a helper whose TypeScript return type is an object type still resolves its body", () => {
  const runEnv = 'export function serverEnv(env: Env, extra: Readonly<Record<string, string>> = {}): Env {\n  return { ...env, ...extra, FIN_SECRETS: "file" };\n}\nexport function serverLaunch(repo: string, o: { serverData: string }): { command: string; args: string[]; env: Env } {\n  return { command: node, args: [join(repo, "apps/finisherd/src/main.ts")], env: serverEnv(process.env, {}) };\n}';
  const root = mkdtempSync(join(tmpdir(), "fin-test-secrets-"));
  try {
    const put = (p, text) => {
      mkdirSync(dirname(join(root, p)), { recursive: true });
      writeFileSync(join(root, p), text);
    };
    put("vitest.config.ts", 'export default { test: { env: { FIN_SECRETS: "file" } } };');
    put("packages/preview/harness/run-env.ts", runEnv);
    put("packages/preview/harness/fixtures.ts", 'import { serverLaunch } from "./run-env.ts";\nconst l = serverLaunch(repo, { serverData });\nspawn(l.command, l.args, { env: l.env });');
    assert.deepEqual(check(root, ["vitest.config.ts", "packages/preview/harness/run-env.ts", "packages/preview/harness/fixtures.ts"]), []);
    put("packages/preview/harness/run-env.ts", runEnv.replace("env: serverEnv(process.env, {})", "env: process.env"));
    assert.ok(check(root, ["vitest.config.ts", "packages/preview/harness/run-env.ts", "packages/preview/harness/fixtures.ts"]).some((l) => l.startsWith("TEST_SECRETS packages/preview/harness/fixtures.ts:")));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("checked: test tooling, not the server, vitest files or docs", () => {
  for (const p of ["scripts/e2e/lib.mjs", "packages/preview/harness/run-env.ts", "packages/eval/src/server.ts", "crates/fin/tests/support/mod.rs", "apps/finisherd/scripts/capture-rpc-fixtures.ts"]) assert.ok(checked(p), p);
  for (const p of ["apps/finisherd/src/main.ts", "apps/finisherd/test/server.test.ts", "packages/eval/src/drive.test.ts", "docs/x.md", "scripts/check-test-secrets.mjs"]) assert.ok(!checked(p), p);
});

test("check: helpers' callers, started-by entries and every vitest config", () => {
  const root = mkdtempSync(join(tmpdir(), "fin-test-secrets-"));
  try {
    const files = {};
    const put = (p, text) => {
      files[p] = text;
      mkdirSync(dirname(join(root, p)), { recursive: true });
      writeFileSync(join(root, p), text);
    };
    put("vitest.config.ts", 'export default { test: { env: { FIN_SECRETS: "file" } } };');
    put("apps/finisherd/test/x.vitest.config.ts", "export default { test: { include: [] } };");
    put("scripts/e2e/lib.mjs", 'export function serverEnv(env = {}) {\n  return { ...process.env, ...env, FIN_SECRETS: "file" };\n}\nexport function startServer(sd, env) {\n  const [cmd, args] = serverCommand(sd);\n  return spawn(cmd, args, { env: serverEnv(env) });\n}');
    put("scripts/e2e/subagents-server.mjs", 'const { serve } = await import(src("main.ts"));');
    put("apps/finisherd/test/support/ndjson-client.ts", 'const MAIN = join(here, "..", "..", "src", "main.ts");\nexport function startServer(sd, env = process.env) {\n  return spawn(process.execPath, [MAIN, "--server-data", sd], { env });\n}');
    put("apps/finisherd/scripts/capture.ts", 'import { startServer } from "../test/support/ndjson-client.ts";\nawait startServer(sd);');
    put("apps/finisherd/scripts/pinned.ts", 'import { startServer } from "../test/support/ndjson-client.ts";\nprocess.env.FIN_SECRETS = "file";\nawait startServer(sd);');
    put("apps/finisherd/test/support/other.ts", 'const MAIN = join(here, "..", "..", "src", "main.ts");\nexport function boot() { return spawn(process.execPath, [MAIN], { env: process.env }); }');
    put("apps/finisherd/scripts/uses-other.ts", 'import { boot } from "../test/support/other.ts";\nboot();');
    const out = check(root, Object.keys(files));
    assert.ok(out.includes("TEST_SECRETS apps/finisherd/test/x.vitest.config.ts: a vitest config that does not pin FIN_SECRETS=file in its env"), out.join("\n"));
    assert.ok(out.some((l) => l.startsWith("TEST_SECRETS apps/finisherd/scripts/capture.ts:")), "a caller of a helper that does not pin");
    assert.ok(!out.some((l) => l.includes("apps/finisherd/scripts/pinned.ts")), out.join("\n"));
    assert.ok(!out.some((l) => l.includes("subagents-server.mjs")), "started by a pinned launcher");
    assert.ok(!out.some((l) => l.includes("scripts/e2e/lib.mjs")), out.join("\n"));
    assert.ok(out.some((l) => l.startsWith("TEST_SECRETS apps/finisherd/scripts/uses-other.ts:") && l.includes("other.ts")), "an unlisted launcher helper outside the checked files");
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
