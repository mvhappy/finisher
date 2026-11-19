import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { AGENTS_OFF, agentSwitchProblem, checkAgentSwitches, cliTripwire, withAgentsOff } from "./cli-guard.mjs";

const tmp = () => mkdtempSync(join(tmpdir(), "e2e-cli-guard-"));
const json = (v) => JSON.stringify(v);

test("both switches explicitly off pass; anything that leaves a CLI on by default does not", () => {
  assert.equal(agentSwitchProblem(json({ agents: AGENTS_OFF })), undefined);
  assert.equal(agentSwitchProblem(json(withAgentsOff({ fonts: { autoFetch: false } }))), undefined);
  // The defaults are on (owner 2026-11-16 "ship"): a missing switch would run the CLI.
  for (const s of [{}, { agents: { finPath: "/f" } }, { agents: { claudeCode: { enabled: false } } }, { agents: { codex: { enabled: false } } }, { agents: { claudeCode: {}, codex: { enabled: false } } }]) {
    assert.match(agentSwitchProblem(json(s)) ?? "", /must be false/, json(s));
  }
  assert.match(agentSwitchProblem("{ not json") ?? "", /not JSON/);
});

test("Claude Code may be on only on a fake-claude (its sidecar beside it); Codex never", () => {
  const dir = tmp();
  try {
    const versions = join(dir, "claude", "versions");
    mkdirSync(versions, { recursive: true });
    const fake = join(versions, "2.1.321");
    writeFileSync(fake, "");
    const on = (path) => json({ agents: { claudeCode: { enabled: true, ...(path === undefined ? {} : { path }) }, codex: { enabled: false } } });
    assert.match(agentSwitchProblem(on(fake)) ?? "", /fake-claude\.json/);
    writeFileSync(join(versions, "fake-claude.json"), "{}");
    assert.equal(agentSwitchProblem(on(fake)), undefined);
    assert.match(agentSwitchProblem(on(undefined)) ?? "", /agents\.claudeCode\.path/);
    assert.match(agentSwitchProblem(json({ agents: { claudeCode: { enabled: false }, codex: { enabled: true } } })) ?? "", /agents\.codex\.enabled must be false/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("withAgentsOff keeps every other key, the agents section's included", () => {
  assert.deepEqual(withAgentsOff({ fonts: { autoFetch: true }, agents: { finPath: "/f", claudeCode: { idleCloseS: 5 } } }), {
    fonts: { autoFetch: true },
    agents: { finPath: "/f", claudeCode: { idleCloseS: 5, enabled: false }, codex: { enabled: false } },
  });
});

test("a server data without settings.json gets both CLIs off; one that could run a CLI is refused", () => {
  const dir = tmp();
  try {
    const sd = join(dir, "s1");
    checkAgentSwitches(sd);
    assert.deepEqual(JSON.parse(readFileSync(join(sd, "settings.json"), "utf8")), { agents: AGENTS_OFF });
    writeFileSync(join(sd, "settings.json"), json({ fonts: { autoFetch: false } }));
    assert.throws(() => checkAgentSwitches(sd), /never execute a real agent CLI/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("the tripwire shadows claude and codex on PATH, fails their run and records it", { skip: process.platform === "win32" }, () => {
  const dir = tmp();
  try {
    const wire = cliTripwire(join(dir, "wire"));
    assert.deepEqual(wire.runs(), []);
    const PATH = `${wire.binDir}:${process.env.PATH}`;
    for (const cli of ["claude", "codex"]) {
      assert.throws(() => execFileSync(cli, ["--version"], { env: { ...process.env, PATH }, stdio: "pipe" }), (e) => e.status === 97);
    }
    assert.deepEqual(wire.runs(), ["claude --version", "codex --version"]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
