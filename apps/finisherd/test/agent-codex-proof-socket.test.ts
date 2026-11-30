// The Codex sandbox proof's socket listener under a deep server data folder: a Unix socket path
// holds at most 103 bytes on macOS (107 on Linux), and `<server-data>/agents/host-<ulid>/fin/`
// passes that under `~/Library/Application Support` for a long user name. The listener then
// lives in the host project folder outside server data (`proofSocketPath`, the Bash proof's rule,
// Gitea #845); a path that fits nowhere is `SOCKET_PATH_TOO_LONG`, never `INTERNAL`.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { proofSocketPath, runProof } from "../src/agent/codex/probe-proof.ts";
import { probeCodex } from "../src/agent/codex/probe.ts";
import type { CodexRpc } from "../src/agent/codex/rpc.ts";
import { openHostSandbox, type SessionSandbox, type SessionSandboxDeps } from "../src/agent/sandbox.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";
import { FAKE_CODEX, installFakeCodex } from "./support/fake-codex.ts";

const POSIX = process.platform !== "win32";
const withFake = test.skipIf(!POSIX || (!existsSync(FAKE_CODEX) && process.env.FIN_REQUIRE_SERVER !== "1"));
const HOST = "host-01M8GQQW3STK7QP7M17NZRJT1Q";
const NAME = "p-0123abcd.sock";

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
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "codex-proof-socket-")));
});
afterEach(() => rmSync(tmp, { recursive: true, force: true }));

const bytes = (p: string) => Buffer.byteLength(p);
async function failure(p: Promise<unknown>): Promise<FinError> {
  return p.then(
    () => {
      throw new Error("expected a failure");
    },
    (e: unknown) => e as FinError,
  );
}
async function run<A>(e: Effect.Effect<A, FinError>): Promise<A> {
  const exit = await Effect.runPromiseExit(e);
  if (Exit.isSuccess(exit)) return exit.value;
  throw exit.cause.reasons.find((r) => r._tag === "Fail")?.error ?? new Error(`failed: ${JSON.stringify(exit.cause)}`);
}

const NOT_READY = (): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } });
function deps(data: string, hosts = join(tmp, "hosts")): SessionSandboxDeps {
  for (const d of [data, hosts]) mkdirSync(d, { recursive: true, mode: 0o700 });
  return { serverData: data, projectDirOf: () => undefined, finPath: "/bin/sh", localEndpoint: join(data, "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, parent: { PATH: "/usr/bin:/bin", LANG: "C.UTF-8" }, hostRoot: hosts };
}
async function inBox<A>(d: SessionSandboxDeps, f: (box: SessionSandbox) => Promise<A>): Promise<A> {
  return run(Effect.scoped(Effect.flatMap(openHostSandbox("probe", "codex", d), (box) => Effect.promise(() => f(box)))));
}
/** A server data folder whose host directories' `fin/<name>` passes both platforms' limit. */
const deepData = () => join(tmp, "d".repeat(60), "server-data");

/**
 * An app server that plays the proof unsandboxed: connects to the command's endpoint for real and
 * prints auto mode's expected line. `seen` records each endpoint it was handed.
 */
function playing(seen: string[]): Pick<CodexRpc, "request"> {
  const request = (_m: never, params: never) =>
    Effect.promise(async () => {
      const endpoint = (params as { command: string[] }).command[5]!;
      seen.push(endpoint);
      const c = await new Promise<string>((resolve) => {
        const s = connect(endpoint);
        s.on("connect", () => (s.end(), resolve("ok"))).on("error", (e: NodeJS.ErrnoException) => resolve(e.code ?? "error"));
      });
      return { exitCode: 0, stdout: `${JSON.stringify({ started: true, a: "ok", b: "EACCES", c })}\n`, stderr: "" };
    });
  return { request } as unknown as Pick<CodexRpc, "request">;
}

describe("proofSocketPath", () => {
  test("a socket that fits stays in the host directory's `fin/`", () => {
    const host = join("/srv/fin", "agents", HOST);
    expect(proofSocketPath(host, "/tmp/fin-host-0123456789abcdef/workspace/" + HOST, "darwin", NAME)).toBe(join(host, "fin", NAME));
  });

  test("deep server data: the host project folder takes it, within the platform's limit", () => {
    const host = join("/Users/a-long-user-name/Library/Application Support/Finisher", "agents", HOST);
    const project = "/private/var/folders/xy/abcdefghijklmnopqrstuvwx0000gn/T/fin-host-0123456789abcdef";
    expect(bytes(join(host, "fin", NAME))).toBeGreaterThan(103);
    const p = proofSocketPath(host, join(project, "workspace", HOST), "darwin", NAME);
    expect(p).toBe(join(project, NAME));
    expect(bytes(p)).toBeLessThanOrEqual(103);
  });

  test("Linux's limit is 107 bytes, macOS's 103", () => {
    const at = (n: number) => `/${"h".repeat(n - 1 - "/fin/".length - NAME.length)}`;
    for (const [os, max] of [["linux", 107], ["darwin", 103]] as const) {
      expect(proofSocketPath(at(max), "/w/ws", os, NAME), os).toBe(join(at(max), "fin", NAME));
      const e = (() => {
        try {
          proofSocketPath(at(max + 1), "/w/ws", os, NAME);
        } catch (x) {
          return x as FinError;
        }
        throw new Error("expected SOCKET_PATH_TOO_LONG");
      })();
      expect(e, os).toMatchObject({ code: "SOCKET_PATH_TOO_LONG", details: { path: join(at(max + 1), "fin", NAME), bytes: max + 1, max } });
      expect(e.fix, os).toBeTruthy();
    }
  });

  test("a host project folder that is too deep as well is SOCKET_PATH_TOO_LONG", () => {
    const host = join("/", "h".repeat(120));
    const project = join("/", "t".repeat(100), "fin-host-0123456789abcdef");
    expect(() => proofSocketPath(host, join(project, "workspace", HOST), "darwin", NAME)).toThrow(expect.objectContaining({ code: "SOCKET_PATH_TOO_LONG", details: { path: join(project, NAME), bytes: bytes(join(project, NAME)), max: 103 } }));
  });
});

describe.skipIf(!POSIX)("runProof under deep server data", () => {
  test("the listener fits, is reached, lives outside server data and is removed", async () => {
    const data = deepData();
    const seen: string[] = [];
    const r = await inBox(deps(data), async (box) => {
      const hostDir = dirname(box.env.TMPDIR!);
      expect(bytes(join(hostDir, "fin", NAME))).toBeGreaterThan(107);
      const out = await runProof({ rpc: playing(seen), mode: "auto", kind: "socket", workspace: box.workspace, hostDir, node: process.execPath }, run);
      expect(readdirSync(dirname(seen[0]!)).filter((n) => n.endsWith(".sock"))).toEqual([]);
      return out;
    });
    expect(r).toEqual({ codexSandbox: "ok" });
    expect(seen).toHaveLength(1);
    expect(bytes(seen[0]!)).toBeLessThanOrEqual(103);
    expect(seen[0]!.startsWith(join(tmp, "hosts", "fin-host-"))).toBe(true);
    expect(seen[0]!.startsWith(data)).toBe(false);
  });

  test("no folder that fits: SOCKET_PATH_TOO_LONG before any command runs", async () => {
    const seen: string[] = [];
    const hostDir = join(deepData(), "agents", HOST);
    const e = await failure(runProof({ rpc: playing(seen), mode: "manual", kind: "socket", workspace: join(tmp, "ws"), hostDir, node: process.execPath }, run));
    expect(e).toMatchObject({ code: "SOCKET_PATH_TOO_LONG", details: { max: process.platform === "linux" ? 107 : 103 } });
    expect(seen).toEqual([]);
  });

  test("a listen that fails is a typed error, not a bare INTERNAL", async () => {
    // A file planted where the folder would be: the listener's folder cannot be made.
    const hostDir = join(tmp, "agents", HOST);
    mkdirSync(hostDir, { recursive: true });
    writeFileSync(join(hostDir, "fin"), "");
    const e = await failure(runProof({ rpc: playing([]), mode: "auto", kind: "socket", workspace: join(tmp, "ws"), hostDir, node: process.execPath }, run));
    expect(e.code).toBe("INTERNAL");
    expect(e.message).toMatch(/sandbox proof/);
    expect(e.details).toMatchObject({ path: expect.stringContaining(join(hostDir, "fin")), cause: "EEXIST" });
  });

  test("the Linux launcher's TCP endpoint is unchanged", async () => {
    const seen: string[] = [];
    const hostDir = join(deepData(), "agents", HOST);
    await runProof({ rpc: playing(seen), mode: "auto", kind: "tcp", workspace: join(tmp, "ws"), hostDir, node: process.execPath }, run);
    expect(seen[0]).toMatch(/^tcp:127\.0\.0\.1:\d+$/);
  });
});

describe("the probe under deep server data (fake-codex)", () => {
  withFake("probe_records_the_proof_under_deep_server_data", async () => {
    const dir = mkdtempSync(join(tmp, "cli-"));
    writeFileSync(join(dir, "script.json"), "{}");
    const binary = installFakeCodex(dir, tmp, { script: "script.json", observed: join(tmp, "observed.json"), version: "0.167.0" });
    for (const mode of ["auto", "manual"] as const) {
      const r = await run(probeCodex({ sandbox: deps(deepData()), binary, timeoutMs: 15_000, mode, finServer: "socket" }));
      expect(r.codexSandbox, mode).toBe("ok");
    }
  });
});
