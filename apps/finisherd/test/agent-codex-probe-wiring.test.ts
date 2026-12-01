// The server's Codex probe wiring (#874, review of e1c555581): planning's seed and a session's open
// probe the version detection read, so a Codex newer than the pin probes as itself and launches.
import type { Session } from "@finisher/contracts";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import type { SessionSpec } from "../src/agent/adapter.ts";
import type { CodexDetection } from "../src/agent/codex/detect.ts";
import { codexLaunch, codexPinFacts } from "../src/agent/codex/launch.ts";
import type { CodexProbeResult } from "../src/agent/codex/probe.ts";
import { codexProbeWiring } from "../src/agent/codex/probe-wiring.ts";
import type { SessionSandboxDeps } from "../src/agent/sandbox.ts";
import { sessionEnv } from "../src/agent/sandbox-env.ts";
import { sessionDirs } from "../src/agent/session-dirs.ts";

const SID = "01JC8Z5Q3M4N6P7R8S9T0VWXYZ";
const session = { id: SID, harness: "codex" } as Session;
const dirs = sessionDirs("/srv/data/agents", SID, "linux");
const spec: SessionSpec = {
  sessionId: SID,
  projectId: "P1",
  model: "gpt-6.1-sol",
  role: "editor",
  mode: "draft",
  system: "You are Finisher's editor.",
  cwd: `/p/P/workspace/${SID}`,
  env: sessionEnv({ session, server: "/run/fin.sock", projectDir: "/p/P", dirs, parent: { PATH: "/usr/bin:/bin", HOME: "/home/u" }, platform: "linux" }),
  providerRef: null,
  tools: ["fin", "workspace_read", "Read"],
};

/** A newer version than the pin (its patch bumped). */
const newer = (() => {
  const [a, b, c] = codexPinFacts().version.split(".").map(Number);
  return `${a}.${b}.${(c ?? 0) + 1}`;
})();

describe("codexProbeWiring (#874, review of e1c555581)", () => {
  test("a_newer_detected_version_probes_and_launches", async () => {
    const asked: (string | undefined)[] = [];
    const detection = { path: "/home/u/.local/bin/codex", real: "/opt/codex/bin/codex", version: newer, pinned: codexPinFacts().version, untested: true, signedIn: true } as CodexDetection;
    const w = codexProbeWiring({
      sandbox: { platform: "linux" } as SessionSandboxDeps,
      search: {},
      mode: () => "auto",
      detect: () => Effect.succeed(detection),
      // As `probeCodex` keys and probes: the version it is given, else the pin's.
      run: (deps) =>
        Effect.sync(() => {
          asked.push(deps.version);
          const version = deps.version ?? codexPinFacts().version;
          return { version, mode: deps.mode, finServer: "socket", sandbox: "direct", codexSandbox: "ok", models: [{ id: "gpt-6.1-sol", displayName: "Sol", isDefault: true }] } as CodexProbeResult;
        }),
    });
    await Effect.runPromise(w.seed);
    const found = await Effect.runPromise(w.probe(detection.real!, "auto", detection.version));
    expect(asked).toEqual([newer, newer]);
    expect(found.version).toBe(newer);
    expect(() => codexLaunch(session, spec, found, "linux", { binary: detection.real!, mode: "auto", version: detection.version })).not.toThrow();
  });
});
