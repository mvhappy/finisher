// Each agent CLI's switch fails closed, end to end (owner 2026-11-16 "ship": on by default, and an
// unusable value, section, `agents` or `settings.json` reads as off; review codex-o of
// `44572463..70dce54d`). For both adapters and each way the setting can be unusable — a malformed
// `enabled`, a malformed adapter section, a malformed top-level `agents`, corrupt JSON, a file
// that cannot be read — the settings read is off, the `agent.providers` line is
// `PROVIDER_UNAVAILABLE`, the CLI is never run (a marker records any run) and the planner refuses
// with `HARNESS_UNKNOWN`, chained as `wiring.ts` chains them.
import { chmodSync, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { sandboxStatus } from "@finisher/fin-node";
import { agentEnforced, sandboxEnv } from "./support/sandbox-env.ts";
import { BUNDLED_CATALOGUE, Catalogue } from "../src/agent/catalogue/catalogue.ts";
import { claudeProviderInfo } from "../src/agent/claude/detect.ts";
import { codexProviderInfo } from "../src/agent/codex/detect.ts";
import { sessionPlanner } from "../src/agent/planner.ts";
import type { StartRequest } from "../src/agent/runtime-deps.ts";
import type { SessionSandboxDeps } from "../src/agent/sandbox.ts";
import { readAgentSettings } from "../src/agent/settings.ts";
import { claudeWiring, codexWiring } from "../src/agent/wiring.ts";
import { P1 } from "./support/agent-journal.ts";
import { PEOPLE } from "./support/runtime-doubles.ts";
import { BUNDLED_ROLES } from "./support/agents-pack.ts";

type Adapter = "claudeCode" | "codex";
const ADAPTERS: readonly Adapter[] = ["claudeCode", "codex"];
// The markers are shell scripts; a read error needs a file mode root ignores.
const POSIX = process.platform !== "win32";
const ROOT = process.getuid?.() === 0;
/** The status with the `agent` profile not ready on this OS (as before its row). */
const NOT_READY = () => ({ ...sandboxStatus(), agent: { kind: "disabled" as const, reason: "profileNotReady" as const } });

let dir: string;
/** The fake CLIs, outside the server data (`dir`), which the agent profile denies. */
let bins: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "agent-adapter-switch-"));
  bins = mkdtempSync(join(tmpdir(), "agent-adapter-switch-bins-"));
});
afterEach(() => {
  rmSync(dir, { recursive: true, force: true });
  rmSync(bins, { recursive: true, force: true });
});

const settingsFile = () => join(dir, "settings.json");
const settings = (v: unknown) => writeFileSync(settingsFile(), JSON.stringify(v));

/** Each unusable setting, written for `adapter`. */
const UNUSABLE: readonly { name: string; write: (adapter: Adapter) => void; skip?: boolean }[] = [
  { name: "a malformed enabled value", write: (a) => settings({ agents: { [a]: { enabled: "true" } } }) },
  { name: "a malformed adapter section", write: (a) => settings({ agents: { [a]: true } }) },
  { name: "a malformed top-level agents", write: () => settings({ agents: ["claudeCode", "codex"] }) },
  { name: "corrupt JSON", write: () => writeFileSync(settingsFile(), '{"agents": {"claudeCode": {"enabled": true}') },
  {
    name: "an unreadable settings.json",
    write: () => {
      settings({ agents: { claudeCode: { enabled: true }, codex: { enabled: true } } });
      chmodSync(settingsFile(), 0o000);
    },
    skip: ROOT,
  },
];

/** A CLI that records it was run (`ran`, a file next to it) and answers nothing usable; where that write is refused it prints `refused` and still exits 0. */
function marker(name: string): { bin: string; ran: string } {
  const bin = join(bins, `${name}-bin`);
  mkdirSync(bin, { recursive: true });
  const ran = join(bin, "ran");
  writeFileSync(join(bin, name), `#!/bin/sh\necho "$@" 2>/dev/null >> '${ran}' || echo refused\n`, { mode: 0o755 });
  // Codex's code-mode host stand-in, which detection requires beside it (#831; never run here).
  if (name === "codex") writeFileSync(join(bin, "codex-code-mode-host"), "", { mode: 0o755 });
  return { bin, ran };
}

/** The adapter's providers line and the planner over it, both on markers. */
function chain(status?: SessionSandboxDeps["status"]) {
  const sandbox = { serverData: dir, ...(status === undefined ? {} : { status }) } as SessionSandboxDeps;
  const claude = marker("claude");
  const codex = marker("codex");
  const pin = { env: { FIN_CODEX_BIN: join(codex.bin, "codex") }, testHooks: true, version: "0.0.0", exists: () => true };
  const info = {
    claudeCode: () => Effect.runPromise(claudeProviderInfo({ sandbox, pathEnv: claude.bin })),
    codex: () => Effect.runPromise(codexProviderInfo({ sandbox, pin })),
  };
  const planner = sessionPlanner({
    roles: BUNDLED_ROLES,
    catalogue: Catalogue.load(BUNDLED_CATALOGUE),
    harnesses: () => new Set(["builtin", "claudeCode", "codex"] as never[]),
    hasKey: () => false,
    local: () => undefined,
    localModels: async () => [],
    claude: claudeWiring(info.claudeCode, dir).planning as never,
    codex: codexWiring(info.codex, dir).planning as never,
  });
  return { info, planner, ran: { claudeCode: claude.ran, codex: codex.ran } };
}

const start = (harness: Adapter): StartRequest => ({ projectId: P1, prompt: "go", harness }) as StartRequest;

const failure = async (p: Promise<unknown>) => (await p.then(() => undefined, (e: unknown) => e)) as { code?: string; details?: Record<string, unknown> } | undefined;

describe.skipIf(!POSIX).each(ADAPTERS)("%s fails closed", (adapter) => {
  for (const c of UNUSABLE) {
    test.skipIf(c.skip === true)(`${c.name}: off, PROVIDER_UNAVAILABLE, never run, HARNESS_UNKNOWN`, async () => {
      const { info, planner, ran } = chain();
      c.write(adapter);
      const read = readAgentSettings(dir);
      expect(read.settings[adapter]).toEqual({ enabled: false });
      expect(read.error).toBeTypeOf("string");
      const line = await info[adapter]();
      expect(line).toMatchObject({ harness: adapter, enabled: false, problem: { code: "PROVIDER_UNAVAILABLE" } });
      expect(await failure(planner.plan(start(adapter), PEOPLE))).toMatchObject({ code: "HARNESS_UNKNOWN", details: { harness: adapter } });
      // Neither CLI ran, the other adapter's included (each case leaves both off or unusable).
      expect(existsSync(ran.claudeCode), "claude ran").toBe(false);
      expect(existsSync(ran.codex), "codex ran").toBe(false);
    });
  }

  test("the marker sees a run: with no settings.json the adapter is on and detection runs the CLI", async () => {
    // Pinned to the agent profile not ready (the CLI runs `direct`): the marker writes beside
    // itself (its twin follows).
    const { info, ran } = chain(NOT_READY);
    expect(readAgentSettings(dir).settings[adapter]).toEqual({ enabled: true });
    const line = await info[adapter]();
    expect(line).toMatchObject({ harness: adapter, enabled: true });
    expect(existsSync(ran[adapter])).toBe(true);
  });

  test("with the agent row forced, detection runs the CLI confined: its write beside itself is refused (twin, #425)", async ({ skip }) => {
    sandboxEnv({ ready: "agent" });
    agentEnforced(sandboxStatus(), `${adapter} detection twin`, skip);
    const { info, ran } = chain();
    // It ran (its `--version` exited 0 and printed `refused`, which is no version; a launcher
    // that could not start it would fail the run instead) and wrote nothing.
    expect(await info[adapter]()).toMatchObject({ harness: adapter, enabled: true, detected: true, problem: { code: "PROVIDER_PROTOCOL", message: expect.stringContaining("--version did not print") } });
    expect(existsSync(ran[adapter])).toBe(false);
  });
});
