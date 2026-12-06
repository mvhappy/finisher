import { randomBytes } from "node:crypto";
import { existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { configDefaults, defineConfig } from "vitest/config";
import { CLIENT_ROOTS, clientProjects, SLOW_TEST_MS } from "./client.vitest.config.ts";
import { longTmpdir } from "./apps/finisherd/test/support/long-tmp.ts";

const strict = process.env.FIN_STRICT_TIMING === "1";
const testTimeout = strict ? 5_000 : 90_000;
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
// runs or worktrees, made and removed by the node project's setup
// (`apps/finisherd/test/support/cli-homes.ts`). Only named here: a run of the client projects
// alone loads this file too and must leave no folder behind.
const cliHomes = process.env.FIN_TEST_CLI_HOMES ?? (process.env.FIN_TEST_CLI_HOMES = join(longTmp ?? tmpdir(), `fin-test-cli-homes-${randomBytes(6).toString("hex")}`));

// Three projects (`pnpm test` runs all): `node`, the server and Rust-backed packages, whose global
// setup builds the fin-node addon and the binaries; and the two client projects
// (client.vitest.config.ts, `pnpm test:client`), which build nothing. A global setup runs only for a
// project with a test file in the run, so it stays the node project's own, never the root's.
export default defineConfig({
  test: {
    slowTestThreshold: SLOW_TEST_MS,
    projects: [
      {
        test: {
          name: "node",
          // Every test starts a process, a database or a server somewhere (many spawn `finisherd`); at
          // load average 30 vitest's 5 s default fails tests that take 1 s alone. A timeout only guards
          // against a hang, so it is generous unless `FIN_STRICT_TIMING=1` (a quiet machine); a test
          // that needs longer (or wants a shorter guard) says so itself. The helpers' waits (`startServer`
          // among them) take this timeout as their floor (`hang-guard.ts`), so a slow step ends in the
          // test's own timeout, never in a shorter helper deadline (owner, #22; 2026-11-30).
          testTimeout,
          hookTimeout: strict ? 10_000 : 60_000,
          // `expect.poll` waits for a condition (an event, a row): like the helpers' waits
          // (`apps/finisherd/test/support/hang-guard.ts`) it asserts that it happens, not how fast, so on
          // a loaded machine it may take as long as the test; vitest's 1 s default failed #1024.
          expect: { poll: { timeout: strict ? 1_000 : testTimeout } },
          include: ["packages/*/src/**/*.test.ts", "packages/*/test/**/*.test.ts", "apps/*/test/**/*.test.ts"],
          // The client packages' tests are the client projects': none of them waits for the builds below.
          exclude: [...configDefaults.exclude, ...CLIENT_ROOTS.map((root) => `${root}/**`)],
          // cli-homes first: its cleanup is registered even when a build in the setups after it fails.
          globalSetup: ["apps/finisherd/test/support/cli-homes.ts", "packages/fin-node/test/build.ts", "apps/finisherd/test/support/fresh-bins.ts"],
          // A test that signals its own process group is refused and fails, naming itself, instead of
          // ending the run with no report (#1107).
          setupFiles: ["apps/finisherd/test/support/own-group-kill-guard.ts"],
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
            // The test timeout, the floor of a helper's wait on a loaded machine (`test/support/hang-guard.ts`).
            FIN_TEST_TIMEOUT_MS: String(testTimeout),
            // Test servers find no CLI of the machine's (#874, `apps/finisherd/src/agent/cli/hermetic.ts`):
            // only `agents.<cli>.path` (a test's fake), never a real `claude` or `codex` on its PATH.
            FIN_TEST_HERMETIC_CLIS: "1",
            // The media workers a test starts multiply their encoder and decoder hang deadlines
            // (`ENCODER_HUNG`, `DECODER_HUNG`) by this, as the Rust media tests' do (#982, its
            // `TEST_HANG_SCALE`): a proxy's 4 s per encoder call is missed on a loaded host (#1033). Only
            // test-hooks builds pass it on (`apps/finisherd/src/jobs/test-hang-scale.ts`) or read it.
            FIN_TEST_HANG_SCALE: "150",
          },
        },
      },
      ...clientProjects(),
    ],
  },
});
