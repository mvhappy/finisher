#!/usr/bin/env node
// End-to-end check: fin → finisherd → WebSocket subscriber.
//
// Builds `fin` (release) and fin-node, starts finisherd in a temp server-data dir, opens an
// `ops.subscribe` stream from rev 0 over the ticketed WebSocket, runs the editing flow
// through the `fin` binary, and asserts the subscriber saw every committed rev in order and
// that its last rev equals `snapshot.get`'s. The server and the temp dir are always cleaned up.
//
// Usage: node scripts/e2e.mjs [--skip-build] [scenario ...]  (default: every scenario, in order)
//
// Builds go to `CARGO_TARGET_DIR` when it is set (else `target/`), and so does the run's
// `fin` and `fin-plugin`. Scenario temp dirs fall back to `/tmp` when `TMPDIR` is so deep that the
// server's unix socket path would pass 104 bytes.
//
// The scenarios are the modules of `scripts/e2e/` that declare `export const SCENARIO = {...}`
// (`scripts/e2e/scenarios.mjs`): each says what it checks at its head, its place in a full run,
// the builds it needs beyond the shared ones and its deadline. A new scenario is one new file;
// nothing here lists them.
//
// After the builds, each scenario has a deadline (E2E_DEADLINE_MS, default 180 s): when it passes,
// the server is killed and the script exits non-zero. Test hooks (scripts/e2e.test.mjs):
// E2E_SERVER_CMD (a JSON array, `{serverData}` substituted) replaces the finisherd command,
// and E2E_START_TIMEOUT_MS bounds the wait for its `finisherd.json` (unset: no bound but the deadline).
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { assertNoTestHooks, build, live, removeTmp } from "./e2e/lib.mjs";
import { cliTripwire } from "./e2e/cli-guard.mjs";
import { loadScenarios, scenarioBuilds } from "./e2e/scenarios.mjs";

// The servers of every scenario keep their secrets in files, never in the OS keychain (5B Decision 4).
process.env.FIN_SECRETS ??= "file";
// Writers are strict in the scenarios too (arch D51, #323): the server checks every error it
// sends against the error catalogue (`apps/finisherd/src/protocol.ts` `strictFrame`).
process.env.FIN_STRICT_ERRORS ??= "1";

// Both agent CLIs are on by default (owner 2026-11-16 "ship"), so a scenario's `agent.providers`
// runs a `claude` or `codex` it finds. Each scenario gets fresh CLI homes of its own, as the unit
// tests do (`vitest.config.ts`): never the user's `~/.claude`, `~/.claude.json` or `~/.codex`.
const cliHomes = mkdtempSync(join(tmpdir(), "fin-e2e-cli-homes-"));
process.on("exit", () => rmSync(cliHomes, { recursive: true, force: true }));
// Settings alone keep a scenario from running a CLI (`e2e/cli-guard.mjs`); a tripwire first on
// `PATH` shadows any real `claude` or `codex` there, and a scenario that ran either fails.
const tripwire = cliTripwire(join(cliHomes, "tripwire"));
function freshCliHomes(name) {
  for (const [key, dir] of [["CLAUDE_CONFIG_DIR", "claude"], ["CODEX_HOME", "codex"]]) {
    process.env[key] = join(cliHomes, name, dir);
    mkdirSync(process.env[key], { recursive: true, mode: 0o700 });
  }
}

export { parseFrames } from "./e2e/lib.mjs";
export { checkRevs } from "./e2e/basic.mjs";

const DEADLINE_MS = Number(process.env.E2E_DEADLINE_MS ?? 180_000);
const SCENARIO_DIR = fileURLToPath(new URL("./e2e/", import.meta.url));

async function main(argv) {
  const names = argv.filter((a) => !a.startsWith("--"));
  const scenarios = await loadScenarios(SCENARIO_DIR);
  const byName = new Map(scenarios.map((s) => [s.name, s]));
  if (!argv.includes("--skip-build")) {
    build("cargo", ["build", "--release", "-p", "fin"]);
    build("cargo", ["build", "--release", "-p", "fin-plugin-cli"]); // publisher tooling: the plugins scenario builds registries with it
    build("pnpm", ["--filter", "@finisher/fin-node", "build"]);
    build("pnpm", ["--filter", "@finisher/fin-node", "build:test"]);
    // Each selected scenario's own builds (`SCENARIO.builds`), each once.
    const selected = names.length === 0 ? scenarios : scenarios.filter((s) => names.includes(s.name));
    for (const [cmd, args] of scenarioBuilds(selected)) build(cmd, args);
  }
  // A fake server (E2E_SERVER_CMD) never reaches `fin`, so the release binary is not needed (or checked).
  if (!process.env.E2E_SERVER_CMD) assertNoTestHooks();
  // The builds run synchronously (a cold release build can take minutes in CI), so the
  // deadline covers the run itself.
  const unknown = names.filter((n) => !byName.has(n));
  if (unknown.length > 0) throw new Error(`unknown scenario ${unknown.join(", ")}; known: ${[...byName.keys()].join(", ")}`);
  // The deadline is per scenario: the sum of the scenarios outgrew one budget (review made it 12).
  if (tripwire.binDir !== undefined) process.env.PATH = `${tripwire.binDir}${delimiter}${process.env.PATH ?? ""}`;
  for (const name of names.length > 0 ? names : [...byName.keys()]) {
    process.stdout.write(`e2e: scenario ${name}\n`);
    freshCliHomes(name);
    const scenario = byName.get(name);
    const before = tripwire.runs().length;
    await withDeadline(scenario.run(), scenario.deadlineFactor * DEADLINE_MS);
    const ran = tripwire.runs().slice(before);
    if (ran.length > 0) throw new Error(`scenario ${name} ran an agent CLI from PATH (${ran.join("; ")}): the run must never execute a real one`);
  }
}

/** Races `work` against `ms`; on expiry the server is killed and the temp dir removed. */
async function withDeadline(work, ms) {
  let timer;
  const expired = new Promise((_, reject) => {
    timer = setTimeout(() => {
      for (const child of live.children) child.kill("SIGKILL");
      if (live.tmp) removeTmp(live.tmp);
      reject(new Error(`watchdog: the run did not finish within ${ms / 1000}s; killed finisherd`));
    }, ms);
  });
  try {
    await Promise.race([work, expired]);
  } finally {
    clearTimeout(timer);
  }
}


if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  main(process.argv.slice(2)).catch((e) => {
    process.stderr.write(`e2e: FAIL: ${e instanceof Error ? e.message : String(e)}\n`);
    process.exitCode = 1;
    // After a watchdog expiry the run may still be pending: do not wait on it. Unref'd, so a
    // clean failure exits as soon as the output is flushed.
    setTimeout(() => process.exit(1), 1000).unref();
  });
}
