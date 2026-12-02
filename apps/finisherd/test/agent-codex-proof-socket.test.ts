// The Codex sandbox proof's socket listener under a deep server data folder: a Unix socket path
// holds at most 103 bytes on macOS (107 on Linux), and `<server-data>/agents/host-<ulid>/fin/`
// passes that under `~/Library/Application Support` for a long user name. The listener then
// lives in the host project folder outside server data (`proofSocketPath`, the Bash proof's rule,
// Gitea #845); a path that fits nowhere is `SOCKET_PATH_TOO_LONG`, never `INTERNAL`.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { connect, createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join, posix } from "node:path";
import type { FinError } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { listenFailure, proofSocketPath, runProof } from "../src/agent/codex/probe-proof.ts";
import { probeCodex } from "../src/agent/codex/probe.ts";
import type { CodexRpc } from "../src/agent/codex/rpc.ts";
import { openHostSandbox, type SessionSandbox, type SessionSandboxDeps } from "../src/agent/sandbox.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";
import { FAKE_CODEX, installFakeCodex } from "./support/fake-codex.ts";

const POSIX = process.platform !== "win32";
const withFake = test.skipIf(!POSIX || (!existsSync(FAKE_CODEX) && process.env.FIN_REQUIRE_SERVER !== "1"));
const HOST = "host-01M8GQQW3STK7QP7M17NZRJT1Q";
const NAME = "p-0123abcd.sock";
/** The faked platforms are POSIX ones: their paths join with `/` on any host (Windows too). */
const pjoin = posix.join;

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
  test("a socket that fits stays at the host directory's `fin/p.sock`", () => {
    const host = pjoin("/srv/fin", "agents", HOST);
    expect(proofSocketPath(host, "/tmp/fin-host-0123456789abcdef/workspace/" + HOST, "darwin", NAME)).toBe(pjoin(host, "fin", "p.sock"));
  });

  test("deep server data: the host project folder takes it, under a random name, within the platform's limit", () => {
    const host = pjoin("/Users/a-long-user-name/Library/Application Support/Finisher", "agents", HOST);
    const project = "/private/var/folders/xy/abcdefghijklmnopqrstuvwx0000gn/T/fin-host-0123456789abcdef";
    expect(bytes(pjoin(host, "fin", "p.sock"))).toBeGreaterThan(103);
    const p = proofSocketPath(host, pjoin(project, "workspace", HOST), "darwin", NAME);
    expect(p).toBe(pjoin(project, NAME));
    expect(bytes(p)).toBeLessThanOrEqual(103);
    // The default name is random: two probes of one server never share the socket.
    const [x, y] = [proofSocketPath(host, pjoin(project, "workspace", HOST), "darwin"), proofSocketPath(host, pjoin(project, "workspace", HOST), "darwin")];
    expect(x).toMatch(/\/p-[0-9a-f]{8}\.sock$/);
    expect(x).not.toBe(y);
  });

  test("Linux's limit is 107 bytes, macOS's 103, measured on `fin/p.sock`", () => {
    // A host directory whose `fin/p.sock` is `n` bytes.
    const at = (n: number) => `/${"h".repeat(n - 1 - "/fin/p.sock".length)}`;
    const project = (n: number) => pjoin(at(n), "..", "fin-host-0123456789abcdef");
    for (const [os, max] of [["linux", 107], ["darwin", 103]] as const) {
      expect(proofSocketPath(at(max), "/w/ws", os, NAME), os).toBe(pjoin(at(max), "fin", "p.sock"));
      expect(proofSocketPath(at(max), pjoin(project(max), "workspace", HOST), os, NAME), os).toBe(pjoin(at(max), "fin", "p.sock"));
      const e = (() => {
        try {
          proofSocketPath(at(max + 1), "/w/ws", os, NAME);
        } catch (x) {
          return x as FinError;
        }
        throw new Error("expected SOCKET_PATH_TOO_LONG");
      })();
      expect(e, os).toMatchObject({ code: "SOCKET_PATH_TOO_LONG", details: { path: pjoin(at(max + 1), "fin", "p.sock"), bytes: max + 1, max } });
      expect(e.fix, os).toMatch(/TMPDIR/);
    }
    // The layout the eval harness hit on macOS: 106 bytes, 3 past the limit, so the project folder.
    const project106 = "/private/var/folders/xy/T/fin-host-0123456789abcdef";
    expect(proofSocketPath(at(106), pjoin(project106, "workspace", HOST), "darwin", NAME)).toBe(pjoin(project106, NAME));
  });

  test("a host project folder that is too deep as well is SOCKET_PATH_TOO_LONG", () => {
    const host = pjoin("/", "h".repeat(120));
    const project = pjoin("/", "t".repeat(100), "fin-host-0123456789abcdef");
    expect(() => proofSocketPath(host, pjoin(project, "workspace", HOST), "darwin", NAME)).toThrow(expect.objectContaining({ code: "SOCKET_PATH_TOO_LONG", details: { path: pjoin(project, NAME), bytes: bytes(pjoin(project, NAME)), max: 103 } }));
  });
});

describe("listenFailure", () => {
  const err = (code: string) => Object.assign(new Error(`listen ${code}`), { code });
  test("EINVAL or ENAMETOOLONG past the OS's limit is SOCKET_PATH_TOO_LONG (the backstop)", () => {
    for (const [os, max] of [["darwin", 103], ["linux", 107]] as const) {
      const long = `/${"s".repeat(max)}`;
      for (const code of ["EINVAL", "ENAMETOOLONG"]) {
        expect(listenFailure(err(code), long, os), `${os} ${code}`).toMatchObject({ code: "SOCKET_PATH_TOO_LONG", details: { path: long, bytes: max + 1, max } });
      }
    }
  });

  test("an EINVAL on a path that fits, or any other errno, is INTERNAL with its cause", () => {
    const short = "/srv/fin/p.sock";
    expect(listenFailure(err("EINVAL"), short, "darwin")).toMatchObject({ code: "INTERNAL", details: { path: short, cause: "EINVAL" } });
    expect(listenFailure(err("EADDRINUSE"), short, "linux")).toMatchObject({ code: "INTERNAL", details: { path: short, cause: "EADDRINUSE" } });
  });

  test.skipIf(!POSIX)("what this OS answers a listen past the limit maps to SOCKET_PATH_TOO_LONG", async () => {
    const long = join(tmp, "s".repeat(200 - tmp.length), "p.sock");
    mkdirSync(dirname(long), { recursive: true });
    const server = createServer();
    const e = await new Promise<unknown>((resolve) => server.once("error", resolve).listen(long, () => resolve(undefined)));
    server.close();
    expect(e, "the listen succeeded").toBeDefined();
    expect(listenFailure(e, long, process.platform)).toMatchObject({ code: "SOCKET_PATH_TOO_LONG", details: { path: long } });
  });
});

describe.skipIf(!POSIX)("runProof under deep server data", () => {
  test("the listener fits, is reached, lives outside server data and is removed", async () => {
    const data = deepData();
    const seen: string[] = [];
    const r = await inBox(deps(data), async (box) => {
      const hostDir = dirname(box.env.TMPDIR!);
      expect(bytes(join(hostDir, "fin", "p.sock"))).toBeGreaterThan(107);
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

  test("a host directory whose `fin` is a file fails the proof with that errno, before any command", async () => {
    const seen: string[] = [];
    const hostDir = join(tmp, "agents", HOST);
    mkdirSync(hostDir, { recursive: true });
    writeFileSync(join(hostDir, "fin"), "");
    const e = await failure(runProof({ rpc: playing(seen), mode: "auto", kind: "socket", workspace: join(tmp, "ws"), hostDir, node: process.execPath }, run));
    expect((e as unknown as NodeJS.ErrnoException).code).toBe("EEXIST");
    expect(seen).toEqual([]);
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
