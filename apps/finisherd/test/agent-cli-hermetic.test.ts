// A test server finds no CLI of the machine's (#874, `src/agent/cli/hermetic.ts`): the vitest run
// sets `FIN_TEST_HERMETIC_CLIS=1`, so a real-looking `claude` or `codex` on the test's `PATH` (as
// on a queue machine with both installed) is never what a default test server detects or runs;
// only `agents.<cli>.path`, a test's fake, is.
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { invalidateCodexDetection } from "../src/agent/codex/detect.ts";
import { locateClaude } from "../src/agent/claude/locate.ts";
import { codexSpec, locateCodex } from "../src/agent/codex/locate.ts";
import { HERMETIC_CLIS_ENV, hermeticClis } from "../src/agent/cli/hermetic.ts";
import { AgentServer } from "./support/agent-server.ts";
import { FAKE_CODEX } from "./support/fake-codex.ts";
import { ok } from "./support/ndjson-client.ts";

const WIN = process.platform === "win32";
const SAVED = { PATH: process.env.PATH, CODEX_HOME: process.env.CODEX_HOME, FIN_TEST_HOOKS: process.env.FIN_TEST_HOOKS, FIN_TEST_SANDBOX_READY: process.env.FIN_TEST_SANDBOX_READY };
let dir: string;
let server: AgentServer | undefined;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "cli-hermetic-"));
});
afterEach(async () => {
  await server?.stop();
  server = undefined;
  for (const [k, v] of Object.entries(SAVED)) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
  invalidateCodexDetection();
  rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

type Line = { harness: string; detected: boolean; path?: string };

describe("test servers find no CLI of the machine's", () => {
  test("the_switch_needs_a_test_hooks_build_and_the_variable", () => {
    expect(hermeticClis({ [HERMETIC_CLIS_ENV]: "1" }, true)).toBe(true);
    expect(hermeticClis({ [HERMETIC_CLIS_ENV]: "1" }, false)).toBe(false);
    expect(hermeticClis({}, true)).toBe(false);
    // The vitest run sets it, so every test server here is hermetic.
    expect(process.env[HERMETIC_CLIS_ENV]).toBe("1");
  });

  test.skipIf(WIN)("a_real_looking_cli_on_path_is_not_what_the_default_test_server_uses", async () => {
    // A `claude` and a `codex` on PATH that answer as the real ones do, in a trusted folder.
    const bin = join(dir, "bin");
    mkdirSync(bin, { mode: 0o755 });
    writeFileSync(join(bin, "claude"), "#!/bin/sh\necho '2.1.999 (Claude Code)'\n");
    writeFileSync(join(bin, "codex"), "#!/bin/sh\necho 'codex-cli 0.167.0'\n");
    chmodSync(join(bin, "claude"), 0o755);
    chmodSync(join(bin, "codex"), 0o755);
    process.env.PATH = `${bin}${delimiter}${SAVED.PATH ?? ""}`;
    // A lookup that is not hermetic finds them: the planted files would be taken.
    expect((await locateClaude({ ownPath: process.env.PATH, platform: process.platform, search: {} })).path).toBe(join(bin, "claude"));
    expect((await locateCodex({ ownPath: process.env.PATH, platform: process.platform, search: {} }, codexSpec())).path).toBe(join(bin, "codex"));

    const data = join(dir, "server-data");
    mkdirSync(data, { recursive: true, mode: 0o700 });
    server = new AgentServer(data);
    await server.start();
    const owner = await server.console();
    const lines = async () => ok<{ providers: Line[] }>(await owner.call("agent.providers", { fresh: true })).providers;
    // Nothing named: neither CLI is detected, the planted ones included.
    for (const harness of ["claudeCode", "codex"]) {
      const line = (await lines()).find((l) => l.harness === harness);
      expect(line, harness).toMatchObject({ detected: false });
      expect(line?.path, harness).toBeUndefined();
    }
    // The fake a test names in `agents.codex.path` is the one detected.
    const fake = join(dir, "fake", "codex");
    mkdirSync(join(dir, "fake"), { mode: 0o755 });
    copyFileSync(FAKE_CODEX, fake);
    chmodSync(fake, 0o755);
    writeFileSync(join(dir, "fake", "fake-codex.json"), JSON.stringify({ root: dir }));
    // Its code-mode host stand-in, which detection requires beside it (#831; never run here).
    writeFileSync(join(dir, "fake", "codex-code-mode-host"), "", { mode: 0o755 });
    const home = join(dir, "codex-home");
    mkdirSync(home, { mode: 0o700 });
    process.env.CODEX_HOME = home;
    process.env.FIN_TEST_HOOKS = "1";
    process.env.FIN_TEST_SANDBOX_READY = "agent";
    writeFileSync(join(data, "settings.json"), JSON.stringify({ agents: { codex: { path: fake } } }));
    invalidateCodexDetection();
    const codex = (await lines()).find((l) => l.harness === "codex");
    // The line names the file detection checked, resolved (macOS's temp folder is a link).
    expect(codex).toMatchObject({ detected: true, path: realpathSync(fake) });
  });
});
