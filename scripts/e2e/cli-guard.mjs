// The e2e run never executes a real agent CLI (review codex-o of `44572463..70dce54d`). Both
// adapters are on by default (owner 2026-11-16 "ship"), so a scenario's `agent.providers`,
// planning or session start would run the `claude` on `PATH` or the bundled Codex. Two guards:
//
// - **Explicit switches** (`checkAgentSwitches`, run by `startServer` before each server): every
//   server's `settings.json` turns both CLIs off (`AGENTS_OFF`, written when a scenario wrote no
//   `settings.json`; `withAgentsOff` for one that does, also when it rewrites the file while the
//   server runs), or, where detection is under test (the claude scenario), turns Claude Code on
//   at an `agents.claudeCode.path` that is a `fake-claude` (its `fake-claude.json` sidecar beside
//   it, `claude-lib.mjs` `installFake`). Codex is always off: no scenario runs it.
// - **A tripwire first on `PATH`** (`cliTripwire`, installed by `scripts/e2e.mjs`): a `claude` and
//   a `codex` that record their run and exit 97, so a real one on `PATH` is never reached, and a
//   scenario that ran either fails.
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

export const AGENTS_OFF = Object.freeze({ claudeCode: Object.freeze({ enabled: false }), codex: Object.freeze({ enabled: false }) });

/** `settings` with both CLIs off, every other key kept. */
export function withAgentsOff(settings = {}) {
  const agents = settings.agents ?? {};
  return { ...settings, agents: { ...agents, claudeCode: { ...agents.claudeCode, enabled: false }, codex: { ...agents.codex, enabled: false } } };
}

/** Why a server's `settings.json` (its text) could run a real agent CLI, or `undefined`. */
export function agentSwitchProblem(text) {
  let settings;
  try {
    settings = JSON.parse(text);
  } catch (e) {
    return `settings.json is not JSON (${e instanceof Error ? e.message : String(e)})`;
  }
  const claude = settings?.agents?.claudeCode;
  if (claude?.enabled === true) {
    if (typeof claude.path !== "string") return "agents.claudeCode.enabled is true without agents.claudeCode.path (a fake-claude)";
    if (!existsSync(join(dirname(claude.path), "fake-claude.json"))) return `agents.claudeCode.path ${claude.path} is not a fake-claude (no fake-claude.json beside it)`;
  } else if (claude?.enabled !== false) {
    return "agents.claudeCode.enabled must be false (or true on a fake-claude)";
  }
  if (settings.agents.codex?.enabled !== false) return "agents.codex.enabled must be false";
  return undefined;
}

/** Before a server starts: a missing `settings.json` gets `AGENTS_OFF`; one that could run a real CLI throws. */
export function checkAgentSwitches(serverData) {
  const file = join(serverData, "settings.json");
  if (!existsSync(file)) {
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    writeFileSync(file, `${JSON.stringify({ agents: AGENTS_OFF })}\n`);
    return;
  }
  const problem = agentSwitchProblem(readFileSync(file, "utf8"));
  if (problem !== undefined) throw new Error(`e2e: ${problem} in ${file}: the run must never execute a real agent CLI (scripts/e2e/cli-guard.mjs)`);
}

/** A `claude` and a `codex` in `dir` that record each run (`runs()`, `"<cli> <args>"`) and exit 97; none on Windows. */
export function cliTripwire(dir) {
  if (process.platform === "win32") return { binDir: undefined, runs: () => [] };
  if (dir.includes("'")) throw new Error(`cliTripwire: ${dir} holds a quote`);
  mkdirSync(dir, { recursive: true });
  const log = join(dir, "ran.log");
  for (const cli of ["claude", "codex"]) {
    const file = join(dir, cli);
    writeFileSync(file, `#!/bin/sh\nprintf '%s\\n' "${cli} $*" >> '${log}'\nexit 97\n`);
    chmodSync(file, 0o755);
  }
  return { binDir: dir, runs: () => (existsSync(log) ? readFileSync(log, "utf8").split("\n").filter(Boolean) : []) };
}
