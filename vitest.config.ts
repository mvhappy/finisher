import { existsSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";
import { longTmpdir } from "./apps/finisherd/test/support/long-tmp.ts";

const strict = process.env.FIN_STRICT_TIMING === "1";
// Tests make a server data in a temp dir, and its `run/fin.sock` must fit a socket path (103
// bytes on macOS): macOS's per-user `TMPDIR` (`/var/folders/…/T`, 48 bytes) leaves too little
// for a test's nested dirs, so they go under `/tmp` there, as the e2e scenarios do
// (`scripts/e2e/lib.mjs` `scenarioTmp`). `/tmp` is a link too, so resolved paths still differ.
const shortTmp = process.platform === "darwin" && Buffer.byteLength(tmpdir()) > 40 && existsSync("/tmp");
// Windows: a hosted runner's `TEMP` is the 8.3 `C:\Users\RUNNER~1\…`, which finisherd resolves to
// its long name and the agent guard refuses (`~<digit>`), so tests and their children take temp
// folders under its long form (#228, `apps/finisherd/test/support/long-tmp.ts`).
const longTmp = process.platform === "win32" ? longTmpdir() : undefined;

// The CLIs' homes of this run (plan 7D Task 19): one fresh pair per run, never shared between
// runs or worktrees, removed at the run's end (`apps/finisherd/test/support/cli-homes.ts`).
const cliHomes = process.env.FIN_TEST_CLI_HOMES ?? (process.env.FIN_TEST_CLI_HOMES = mkdtempSync(join(longTmp ?? tmpdir(), "fin-test-cli-homes-")));

export default defineConfig({
  test: {
    // Every test starts a process, a database or a server somewhere (many spawn `finisherd`); at
    // load average 30 vitest's 5 s default fails tests that take 1 s alone. A timeout only guards
    // against a hang, so it is generous unless `FIN_STRICT_TIMING=1` (a quiet machine); a test
    // that needs longer (or wants a shorter guard) says so itself. A test may start `finisherd` in
    // its body, and `startServer` waits at least 60 s for it, so the test's own guard is longer
    // (owner, #22).
    testTimeout: strict ? 5_000 : 90_000,
    hookTimeout: strict ? 10_000 : 60_000,
    include: ["packages/*/src/**/*.test.ts", "packages/*/test/**/*.test.ts", "apps/*/test/**/*.test.ts"],
    // cli-homes first: its cleanup is registered even when a build in the setups after it fails.
    globalSetup: ["apps/finisherd/test/support/cli-homes.ts", "packages/fin-node/test/build.ts", "apps/finisherd/test/support/fresh-bins.ts"],
    env: {
      // fin-node tests load the `test-hooks` build, never the production binary.
      FIN_NODE_BINARY_DIR: fileURLToPath(new URL("packages/fin-node/test/native/", import.meta.url)),
      ...(shortTmp ? { TMPDIR: "/tmp" } : {}),
      ...(longTmp === undefined ? {} : { TEMP: longTmp, TMP: longTmp }),
      // Servers under test keep their secrets in files, never in the OS keychain (5B Decision 4).
      FIN_SECRETS: "file",
      // Agent CLIs run on the CLI's own home (plan 7D Task 19): a test never reaches the user's
      // real `~/.claude`, `~/.claude.json` or `~/.codex`. A test that signs a CLI in names its own
      // temporary home (`test/support/claude-sign-in.ts`).
      CLAUDE_CONFIG_DIR: join(cliHomes, "claude"),
      CODEX_HOME: join(cliHomes, "codex"),
      // Writers are strict in tests (arch D51, #323): every error a server under test sends is
      // checked against the error catalogue as it is encoded (`apps/finisherd/src/protocol.ts`
      // `strictFrame`); a refused one fails its request as `INTERNAL`, naming code, path, reason.
      FIN_STRICT_ERRORS: "1",
      // Test servers find no CLI of the machine's (#874, `apps/finisherd/src/agent/cli/hermetic.ts`):
      // only `agents.<cli>.path` (a test's fake), never a real `claude` or `codex` on its PATH.
      FIN_TEST_HERMETIC_CLIS: "1",
    },
  },
});
