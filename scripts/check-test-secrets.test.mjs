import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { check, checked, launches, pins } from "./check-test-secrets.mjs";

test("launches: every way a test launcher starts finisherd", () => {
  assert.ok(launches('spawn(process.execPath, [join(ROOT, "apps", "finisherd", "src", "main.ts"), "--server-data", sd])'));
  assert.ok(launches('Command::new("node").arg(repo.join("apps/finisherd/src/main.ts"))'));
  assert.ok(launches("const [cmd, args] = lib.serverCommand(serverData); const child = spawn(cmd, args, { env });"));
  assert.ok(!launches("const [cmd, args] = lib.serverCommand(serverData);"), "no process started");
  assert.ok(launches('const { serve } = await import(src("main.ts"));'));
  assert.ok(launches('import { serve } from "../src/main.ts";'));
  assert.ok(!launches('import { runConsole } from "../src/console/main.ts";'));
  // A source location in test data, and a comment naming the entry, are not launches.
  assert.ok(!launches('let frame = json!({ "location": "apps/finisherd/src/main.ts:12" }); let child = Command::new("x");'));
  assert.ok(!launches('const where = "apps/finisherd/src/main.ts";'));
  assert.ok(!launches("// started like apps/finisherd/src/main.ts"));
});

test("pins: FIN_SECRETS set to file, in any of the forms the launchers use", () => {
  for (const ok of ['env: { FIN_SECRETS: "file" }', '.env("FIN_SECRETS", "file")', 'process.env.FIN_SECRETS = "file";', '{ ...base, ...env, FIN_SECRETS: "file" }']) assert.ok(pins(ok), ok);
  assert.ok(!pins('process.env.FIN_SECRETS ??= "file";'), "a caller's auto would win");
  assert.ok(!pins('FIN_SECRETS: "auto"'));
  assert.ok(!pins('// FIN_SECRETS: "file"'));
});

test("checked: test tooling, not the server, vitest files or docs", () => {
  for (const p of ["scripts/e2e/lib.mjs", "packages/preview/harness/run-env.ts", "packages/eval/src/server.ts", "crates/fin/tests/support/mod.rs", "apps/finisherd/scripts/capture-rpc-fixtures.ts"]) assert.ok(checked(p), p);
  for (const p of ["apps/finisherd/src/main.ts", "apps/finisherd/test/server.test.ts", "packages/eval/src/drive.test.ts", "scripts/e2e/lib.test.mjs", "docs/x.md", "scripts/check-test-secrets.mjs"]) assert.ok(!checked(p), p);
});

test("check: a launcher without the pin is a finding; one started by a pinned launcher is not", () => {
  const root = mkdtempSync(join(tmpdir(), "fin-test-secrets-"));
  try {
    const put = (p, text) => {
      mkdirSync(dirname(join(root, p)), { recursive: true });
      writeFileSync(join(root, p), text);
    };
    put("vitest.config.ts", 'export default { test: { env: { FIN_SECRETS: "file" } } };');
    put("scripts/e2e/lib.mjs", 'spawn(process.execPath, [join(ROOT, "apps", "finisherd", "src", "main.ts")], { env: { ...process.env, FIN_SECRETS: "file" } });');
    put("scripts/e2e/subagents-server.mjs", 'const { serve } = await import(src("main.ts"));');
    put("scripts/other.mjs", 'spawn("node", ["apps/finisherd/src/main.ts"]);');
    const paths = ["vitest.config.ts", "scripts/e2e/lib.mjs", "scripts/e2e/subagents-server.mjs", "scripts/other.mjs"];
    assert.deepEqual(check(root, paths), ["TEST_SECRETS scripts/other.mjs: starts finisherd without FIN_SECRETS=file (its data key would stay in the OS keychain)"]);
    put("vitest.config.ts", "export default { test: { env: {} } };");
    assert.ok(check(root, paths).includes("TEST_SECRETS vitest.config.ts: the vitest suites' env does not pin FIN_SECRETS=file"));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
