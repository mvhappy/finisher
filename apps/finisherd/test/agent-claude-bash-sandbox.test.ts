// Claude Code's own Bash sandbox, the review of 7D Task 20 (S1, S5, nit): where Finisher's profile
// confines the CLI process (and only there) no sandbox keys are written; the probe asks the CLI's
// `sandbox status` only of versions known to have it, and never trusts an answer from before the
// host's helpers changed.
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { underFinisherProfile } from "../src/agent/claude/bash-sandbox.ts";
import { openSessionSandbox, type SessionSandbox, type SessionSandboxDeps } from "../src/agent/sandbox.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";

const WIN = process.platform === "win32";
const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY };
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
  process.env.FIN_TEST_SANDBOX_READY = "agent";
});
afterAll(() => {
  for (const [k, v] of [["FIN_TEST_HOOKS", saved.hooks], ["FIN_TEST_SANDBOX_READY", saved.ready]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
});

let tmp: string;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-claude-bash-sandbox-")));
});
afterEach(() => rmSync(tmp, { recursive: true, force: true }));

const withAgent = (agent: SandboxStatus["agent"]): (() => SandboxStatus) => () => ({ ...sandboxStatus(), agent });
const SESSION = { id: "01S0000000000000000000000A", projectId: "01P0000000000000000000000A", harness: "claudeCode", mode: "draft" } as unknown as Session;

function deps(status: () => SandboxStatus, cliConfigDir: boolean): SessionSandboxDeps {
  const data = join(tmp, "data");
  const project = join(tmp, "P");
  for (const d of [data, project, join(tmp, "hosts"), join(tmp, "claude-home")]) mkdirSync(d, { recursive: true, mode: 0o700 });
  const parent = { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: join(tmp, "home"), LANG: "C.UTF-8", ...(cliConfigDir ? { CLAUDE_CONFIG_DIR: join(tmp, "claude-home") } : {}) };
  return { serverData: data, projectDirOf: () => project, finPath: "/bin/sh", localEndpoint: join(data, "run", "fin.sock"), agentListener: async () => "tcp:127.0.0.1:4711", status, killGraceMs: 2000, parent, hostRoot: join(tmp, "hosts") };
}

async function within<A>(open: Effect.Effect<SessionSandbox, unknown, Scope.Scope>, f: (box: SessionSandbox) => Promise<A> | A): Promise<A> {
  const scope = await Effect.runPromise(Scope.make());
  try {
    return await f(await Effect.runPromise(Scope.provide(scope)(open) as Effect.Effect<SessionSandbox>));
  } finally {
    await Effect.runPromise(Scope.close(scope, Exit.void));
  }
}

describe("under Finisher's profile (review S1)", () => {
  test("only an enforced profile around the CLI process counts, never a launcher that confines nothing", () => {
    const enforced = { kind: "enforced", detail: "x" } as const;
    const off = { kind: "disabled", reason: "landlockDisabled" } as const;
    expect(underFinisherProfile({ mode: "launcher", status: enforced })).toBe(true);
    // Landlock off: the launcher starts the CLI but confines nothing (F2).
    expect(underFinisherProfile({ mode: "launcher", status: off })).toBe(false);
    // The CLI process alone `direct` (O5).
    expect(underFinisherProfile({ mode: "launcher", status: enforced, cliUnconfined: "O5" })).toBe(false);
    expect(underFinisherProfile({ mode: "direct", status: { kind: "disabled", reason: "profileNotReady" } })).toBe(false);
    expect(underFinisherProfile(undefined)).toBe(false);
  });

  test.skipIf(WIN)("a session sandbox opened under FIN_TEST_SANDBOX_READY with Landlock disabled is not Finisher's profile", async () => {
    // `CLAUDE_CONFIG_DIR` set (no O5): the CLI process would be launched under the launcher.
    await within(openSessionSandbox(SESSION, "claudeCode", deps(withAgent({ kind: "disabled", reason: "landlockDisabled" }), true)), (box) => {
      expect(box.mode).toBe("launcher");
      expect(box.cliUnconfined).toBeUndefined();
      expect(underFinisherProfile(box)).toBe(false);
    });
    await within(openSessionSandbox(SESSION, "claudeCode", deps(withAgent({ kind: "enforced", detail: "stub" }), true)), (box) => {
      expect(underFinisherProfile(box)).toBe(true);
    });
    // On `~/.claude` (O5) the CLI process alone runs `direct`, enforced or not.
    await within(openSessionSandbox(SESSION, "claudeCode", deps(withAgent({ kind: "enforced", detail: "stub" }), false)), (box) => {
      expect(underFinisherProfile(box)).toBe(false);
    });
  });
});
