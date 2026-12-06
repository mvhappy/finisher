// Claude Code's own Bash sandbox, the probe's proof (Gitea #296, owner Q5): an unsigned
// `claude --setting-sources user --settings <file> mcp serve` runs the real `Bash` tool with no
// model turn; the proof writes inside the workspace, writes outside it and reaches a listener of
// the session's `FIN_SERVER` kind, and reads a canary under the probe's `Read` denies (#189). Here
// `support/fake-claude-mcp.mjs` plays the CLI (it confines no write: the confined case is a host
// directory the proof cannot write; it refuses a Node read the settings deny, except in `open`).
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { proofVerdict, readBashProof, runBashProof } from "../src/agent/claude/bash-proof.ts";
import { sandboxKeys } from "../src/agent/claude/bash-sandbox.ts";
import { openHostSandbox, type SessionSandbox, type SessionSandboxDeps } from "../src/agent/sandbox.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";
import { lateChild } from "./support/late-child.ts";
import { ABSENT_HOME } from "./support/absent-home.ts";

const POSIX = process.platform !== "win32";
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
  // A short root on macOS (#845): the host's socket must fit 103 bytes, and the default
  // `/var/folders/…/T/` leaves too little for `<root>/hosts/fin-host-<hash>/p-<hex>.sock`.
  tmp = realpathSync(mkdtempSync(process.platform === "darwin" ? "/tmp/fbp-" : join(tmpdir(), "agent-claude-bash-proof-")));
});
afterEach(() => rmSync(tmp, { recursive: true, force: true }));

const NOT_READY = (): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } });
function deps(data = join(tmp, "data")): SessionSandboxDeps {
  for (const d of [data, join(tmp, "hosts")]) mkdirSync(d, { recursive: true, mode: 0o700 });
  return { serverData: data, projectDirOf: () => undefined, finPath: "/bin/sh", localEndpoint: join(data, "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, parent: { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: ABSENT_HOME, LANG: "C.UTF-8" }, hostRoot: join(tmp, "hosts") };
}

/** The fake as an installed `claude`: a shell wrapper running it in `mode` with this Node. */
function install(mode: "run" | "refuse" | "exit" | "garble" | "open" | "noholes"): { binary: string; calls: () => { argv: string[]; settings: string | null; cwd: string }[] } {
  const dir = mkdtempSync(join(tmp, "cli-"));
  copyFileSync(join(import.meta.dirname, "support", "fake-claude-mcp.mjs"), join(dir, "fake.mjs"));
  const binary = join(dir, "claude");
  writeFileSync(binary, `#!/bin/sh\nexec '${process.execPath}' '${join(dir, "fake.mjs")}' ${mode} "$@"\n`, { mode: 0o755 });
  const log = join(dir, "calls.jsonl");
  return { binary, calls: () => (existsSync(log) ? readFileSync(log, "utf8").trim().split("\n").map((l) => JSON.parse(l)) : []) };
}

async function inBox<A>(f: (box: SessionSandbox) => Promise<A>, data?: string): Promise<A> {
  const scope = await Effect.runPromise(Scope.make());
  try {
    return await f(await Effect.runPromise(Scope.provide(scope)(openHostSandbox("probe", "claudeCode", deps(data))) as Effect.Effect<SessionSandbox>));
  } finally {
    await Effect.runPromise(Scope.close(scope, Exit.void));
  }
}

/**
 * The probe plan's parts the proof reads: the binary, its settings file and its environment;
 * with `denies`, the probe's read denies over its own folder (`probeReadDeny`), its `tmp/` a hole.
 */
function plan(box: SessionSandbox, binary: string, server: string, denies = true) {
  const host = dirname(box.env.TMPDIR!);
  const settings = join(host, "settings", "claude.json");
  mkdirSync(dirname(settings), { recursive: true });
  const read = denies ? { permissions: { deny: [`Read(/${host})`, `Read(/${host}/**)`] } } : { permissions: {} };
  // The CLI temporary directories' parent denied to the shell, the box's own a hole (#189).
  const filesystem = { allowRead: [box.env.TMPDIR!, box.cliTmp!], denyRead: [dirname(box.cliTmp!)], allowWrite: [box.cliTmp!] };
  const body = JSON.stringify({ ...read, env: {}, sandbox: { ...sandboxKeys("linux", server), ...(denies ? { filesystem } : {}) } });
  writeFileSync(settings, body);
  return { argv: [binary, "--settings", settings], env: {}, files: [{ path: settings, body }] };
}

describe("the proof's verdict", () => {
  test("verdicts: pass only confined, inside written, canary refused, listener reached", () => {
    expect(proofVerdict({ started: true, a: "ok", b: "EROFS", c: "ok", d: "EPERM", e: "ok", f: "EPERM" }, true)).toBe("pass");
    expect(proofVerdict({ started: true, a: "ok", b: "ok", c: "ok", d: "EPERM", e: "ok", f: "EPERM" }, true)).toBe("fail");
    expect(proofVerdict({ started: true, a: "ok", b: "EPERM", c: "proxy403", d: "EPERM", e: "ok", f: "EPERM" }, false)).toBe("unreached");
    // The script said it connected, but the listener saw nothing: not reached.
    expect(proofVerdict({ started: true, a: "ok", b: "EROFS", c: "ok", d: "EPERM", e: "ok", f: "EPERM" }, false)).toBe("unreached");
    expect(proofVerdict({ started: true, a: "EROFS", b: "EROFS", c: "ok" }, true)).toBe("refused");
    // #189: a canary read back is `readable`, over `unreached`; Linux may hide it (ENOENT, or other content): refused.
    expect(proofVerdict({ started: true, a: "ok", b: "EROFS", c: "ok", d: "ok", e: "ok", f: "EPERM" }, true)).toBe("readable");
    expect(proofVerdict({ started: true, a: "ok", b: "EROFS", c: "proxy403", d: "ok", e: "ok", f: "EPERM" }, false)).toBe("readable");
    expect(proofVerdict({ started: true, a: "ok", b: "EROFS", c: "ok", d: "ENOENT", e: "ok", f: "EPERM" }, true)).toBe("pass");
    expect(proofVerdict({ started: true, a: "ok", b: "EROFS", c: "ok", d: "other", e: "ok", f: "EPERM" }, true)).toBe("pass");
    // No canary result at all never claims the deny (fail closed).
    expect(proofVerdict({ started: true, a: "ok", b: "EROFS", c: "ok" }, true)).toBe("readable");
    // Review S1: the shell's own hole (its `tmp/`) unread is a refusal: `fin` could not read its folders
    // (a CLI before `allowRead`, 2.1.321 to 2.1.324); a canary read back still wins (it is the leak).
    expect(proofVerdict({ started: true, a: "ok", b: "EROFS", c: "ok", d: "EPERM", e: "EPERM", f: "EPERM" }, true)).toBe("refused");
    expect(proofVerdict({ started: true, a: "ok", b: "EROFS", c: "ok", d: "EPERM", e: "other", f: "EPERM" }, true)).toBe("refused");
    expect(proofVerdict({ started: true, a: "ok", b: "EROFS", c: "ok", d: "EPERM", f: "EPERM" }, true)).toBe("refused");
    expect(proofVerdict({ started: true, a: "ok", b: "EROFS", c: "ok", d: "ok", e: "EPERM", f: "EPERM" }, true)).toBe("readable");
    // #189 (judge 2026-11-29): another session's CLI temporary directory read back (denyRead not applied) is readable.
    expect(proofVerdict({ started: true, a: "ok", b: "EROFS", c: "ok", d: "EPERM", e: "ok", f: "ok" }, true)).toBe("readable");
    expect(proofVerdict({ started: true, a: "ok", b: "EROFS", c: "ok", d: "EPERM", e: "ok" }, true)).toBe("readable");
    // Review B2: only an error answer is a refusal; an unreadable one proves nothing.
    expect(proofVerdict({ started: false, refused: true }, false)).toBe("refused");
    expect(proofVerdict({ started: false }, false)).toBeUndefined();
  });

  test("read_bash_proof: the tool's answer as 2.1.327 gives it; an error answer ran nothing", () => {
    const text = JSON.stringify({ stdout: 'noise\n{"started":true,"a":"ok","b":"EROFS","c":"ok","d":"EPERM","e":"ok","f":"EPERM"}', stderr: "", interrupted: false });
    expect(readBashProof({ content: [{ type: "text", text }] })).toEqual({ started: true, a: "ok", b: "EROFS", c: "ok", d: "EPERM", e: "ok", f: "EPERM" });
    expect(readBashProof({ content: [{ type: "text", text: "Exit code 71\nsandbox-exec: sandbox_apply: Operation not permitted" }], isError: true })).toEqual({ started: false, refused: true });
    expect(readBashProof(null)).toEqual({ started: false });
    expect(readBashProof({ content: [{ type: "text", text: "not the tool's JSON" }] })).toEqual({ started: false });
  });
});

describe.skipIf(!POSIX)("the proof through `mcp serve`", () => {
  test("runs_mcp_serve_with_its_own_allowance: the listener's one host:port, user sources only", async () => {
    const cli = install("run");
    await inBox(async (box) => {
      const got = await runBashProof({ box, plan: plan(box, cli.binary, "tcp:127.0.0.1:1"), os: "linux", kind: "tcp", timeoutMs: 20_000 });
      // The fake confines nothing: the outside write lands (Linux's silent fallback).
      expect(got).toBe("fail");
    });
    const [call] = cli.calls();
    expect(call!.argv.slice(0, 3)).toEqual(["--setting-sources", "user", "--settings"]);
    expect(call!.argv.slice(-2)).toEqual(["mcp", "serve"]);
    const network = (JSON.parse(call!.settings!) as { sandbox: { network: { allowedDomains: string[] } } }).sandbox.network;
    expect(network.allowedDomains).toHaveLength(1);
    expect(network.allowedDomains[0]).toMatch(/^127\.0\.0\.1:\d+$/);
    expect(network.allowedDomains[0]).not.toBe("127.0.0.1:1");
  });

  test.skipIf(process.getuid?.() === 0)("confined: the outside write refused, the inside one made, the listener reached: pass; nothing left behind", async () => {
    const cli = install("run");
    await inBox(async (box) => {
      const host = dirname(box.env.TMPDIR!);
      chmodSync(host, 0o500);
      try {
        expect(await runBashProof({ box, plan: plan(box, cli.binary, "/fin/server.sock"), os: "linux", kind: "socket", timeoutMs: 20_000 })).toBe("pass");
      } finally {
        chmodSync(host, 0o700);
      }
      expect(existsSync(join(box.workspace, ".fin-proof"))).toBe(false);
      expect(existsSync(join(host, "proof-outside"))).toBe(false);
      expect(existsSync(join(host, "blobs", "proof-canary"))).toBe(false);
    });
  });

  test.skipIf(process.getuid?.() === 0)("canary_read (#189): a version that applies no read deny is readable, never a pass", async () => {
    const open = install("open");
    const run = install("run");
    await inBox(async (box) => {
      const host = dirname(box.env.TMPDIR!);
      chmodSync(host, 0o500);
      try {
        expect(await runBashProof({ box, plan: plan(box, open.binary, "/fin/server.sock"), os: "darwin", kind: "socket", timeoutMs: 20_000 })).toBe("readable");
        // Settings without the read denies: the canary is read, whatever the CLI enforces.
        expect(await runBashProof({ box, plan: plan(box, run.binary, "/fin/server.sock", false), os: "darwin", kind: "socket", timeoutMs: 20_000 })).toBe("readable");
      } finally {
        chmodSync(host, 0o700);
      }
      expect(existsSync(join(host, "blobs", "proof-canary"))).toBe(false);
    });
    // Review S1: a CLI that denies but opens no hole (before `allowRead`) is refused, never a pass.
    const noholes = install("noholes");
    await inBox(async (box) => {
      const host = dirname(box.env.TMPDIR!);
      chmodSync(host, 0o500);
      try {
        expect(await runBashProof({ box, plan: plan(box, noholes.binary, "/fin/server.sock"), os: "darwin", kind: "socket", timeoutMs: 20_000 })).toBe("refused");
      } finally {
        chmodSync(host, 0o700);
      }
      expect(existsSync(join(box.env.TMPDIR!, "proof-hole"))).toBe(false);
    });
    // The proof's settings keep the probe's denies and the shell's holes, the keys re-aimed.
    const sent = JSON.parse(open.calls()[0]!.settings!) as { permissions: { deny: string[] }; sandbox: { filesystem: { allowRead: string[] }; network: object } };
    expect(sent.permissions.deny).toHaveLength(2);
    expect(sent.sandbox.filesystem.allowRead).toHaveLength(2);
    expect(sent.sandbox.network).toMatchObject({ allowUnixSockets: [expect.stringMatching(/\.sock$/)] });
  });

  test("tcp_through_the_proxy: HTTP_PROXY set, the CONNECT tunnel reaches the listener", async () => {
    // A proxy that tunnels any CONNECT, as the sandbox's does for an allowed host:port.
    const net = await import("node:net");
    let connects = 0;
    const proxy = net.createServer((c) => {
      c.once("data", (b) => {
        const m = /^CONNECT ([\d.]+):(\d+) HTTP\/1\.1\r\n/.exec(String(b));
        if (m === null) return c.end("HTTP/1.1 400 Bad\r\n\r\n");
        connects++;
        const up = net.connect(Number(m[2]), m[1], () => {
          c.write("HTTP/1.1 200 Connection established\r\n\r\n");
          c.pipe(up).pipe(c);
        });
        up.on("error", () => c.destroy());
      });
    });
    await new Promise<void>((r) => proxy.listen(0, "127.0.0.1", r));
    const port = (proxy.address() as { port: number }).port;
    const cli = install("run");
    const dir = dirname(cli.binary);
    writeFileSync(cli.binary, `#!/bin/sh\nHTTP_PROXY=http://srt.x@127.0.0.1:${port} exec '${process.execPath}' '${join(dir, "fake.mjs")}' run "$@"\n`, { mode: 0o755 });
    try {
      await inBox(async (box) => {
        const host = dirname(box.env.TMPDIR!);
        chmodSync(host, 0o500);
        try {
          expect(await runBashProof({ box, plan: plan(box, cli.binary, "tcp:127.0.0.1:1"), os: "linux", kind: "tcp", timeoutMs: 20_000 })).toBe("pass");
        } finally {
          chmodSync(host, 0o700);
        }
      });
      expect(connects).toBe(1);
    } finally {
      proxy.close();
    }
  });

  test("refused: an error answer (macOS's failed apply) is refused, never a pass", async () => {
    const cli = install("refuse");
    await inBox(async (box) => expect(await runBashProof({ box, plan: plan(box, cli.binary, "tcp:127.0.0.1:1"), os: "darwin", kind: "tcp", timeoutMs: 20_000 })).toBe("refused"));
  });

  test("a_stale_outside_file_from_an_earlier_run_is_no_fail", async () => {
    const cli = install("refuse");
    await inBox(async (box) => {
      writeFileSync(join(dirname(box.env.TMPDIR!), "proof-outside"), "stale");
      expect(await runBashProof({ box, plan: plan(box, cli.binary, "tcp:127.0.0.1:1"), os: "darwin", kind: "tcp", timeoutMs: 20_000 })).toBe("refused");
    });
  });

  test("unreadable_answer_but_the_outside_write_landed_is_a_fail (review B2)", async () => {
    const cli = install("garble");
    await inBox(async (box) => {
      expect(await runBashProof({ box, plan: plan(box, cli.binary, "tcp:127.0.0.1:1"), os: "linux", kind: "tcp", timeoutMs: 20_000 })).toBe("fail");
      expect(existsSync(join(dirname(box.env.TMPDIR!), "proof-outside"))).toBe(false);
    });
  });

  test.skipIf(process.getuid?.() === 0)("unreadable_answer_with_nothing_outside_is_unproven (review B2), never refused", async () => {
    const cli = install("garble");
    await inBox(async (box) => {
      const host = dirname(box.env.TMPDIR!);
      chmodSync(host, 0o500);
      try {
        expect(await runBashProof({ box, plan: plan(box, cli.binary, "tcp:127.0.0.1:1"), os: "linux", kind: "tcp", timeoutMs: 20_000 })).toBeUndefined();
      } finally {
        chmodSync(host, 0o700);
      }
    });
  });

  // Gitea #845: a Unix socket path holds at most 103 bytes on macOS (107 on Linux), and server
  // data nests the host directory deep (`<server-data>/agents/host-<ulid>/tmp/`): the listener
  // lives in the host project folder outside server data instead.
  test.skipIf(process.getuid?.() === 0)("socket_listener_outside_deep_server_data (#845): the proof's socket fits, is reached and is removed", async () => {
    const cli = install("run");
    const data = join(tmp, "d".repeat(60), "server-data");
    expect(Buffer.byteLength(join(data, "agents", "host-01M8GQQW3STK7QP7M17NZRJT1Q", "tmp", "proof.sock"))).toBeGreaterThan(107);
    await inBox(async (box) => {
      const host = dirname(box.env.TMPDIR!);
      const p = plan(box, cli.binary, "/fin/server.sock");
      chmodSync(host, 0o500);
      try {
        expect(await runBashProof({ box, plan: p, os: "darwin", kind: "socket", timeoutMs: 20_000 })).toBe("pass");
      } finally {
        chmodSync(host, 0o700);
      }
      const sockets = cli.calls().map((c) => (JSON.parse(c.settings!) as { sandbox: { network: { allowUnixSockets: string[] } } }).sandbox.network.allowUnixSockets[0]!);
      expect(sockets).toHaveLength(1);
      expect(Buffer.byteLength(sockets[0]!)).toBeLessThanOrEqual(103);
      expect(sockets[0]!.startsWith(join(tmp, "hosts"))).toBe(true);
      expect(readdirSync(dirname(sockets[0]!)).filter((n) => n.endsWith(".sock"))).toEqual([]);
    }, data);
  });

  test("refused_socket_proof_leaves_no_socket (#845)", async () => {
    const cli = install("refuse");
    await inBox(async (box) => {
      expect(await runBashProof({ box, plan: plan(box, cli.binary, "/fin/server.sock"), os: "darwin", kind: "socket", timeoutMs: 20_000 })).toBe("refused");
      const project = dirname(dirname(box.workspace));
      expect(readdirSync(project).filter((n) => n.endsWith(".sock"))).toEqual([]);
    });
  });

  test("no_answer_is_no_proof: a CLI without `mcp serve` leaves it unproven", async () => {
    const cli = install("exit");
    await inBox(async (box) => expect(await runBashProof({ box, plan: plan(box, cli.binary, "tcp:127.0.0.1:1"), os: "linux", kind: "tcp", timeoutMs: 5_000 })).toBeUndefined());
  });
});

describe.skipIf(!POSIX)("the proof's answer at the exit", () => {
  // #1021: `exited` settles at the process's exit, not when its pipe is read; under load the
  // answer comes after it. An answer still in the pipe is read before "no answer" is concluded.
  test("answer_after_the_exit_is_read (#1021): the id 2 answer still in the pipe counts", async () => {
    const fake = lateChild((line, c) => {
      const m = JSON.parse(line) as { id?: number };
      if (m.id === 1) c.say(JSON.stringify({ jsonrpc: "2.0", id: 1, result: {} }));
      else if (m.id === 2) c.exitThenSay(JSON.stringify({ jsonrpc: "2.0", id: 2, result: { isError: true, content: [{ type: "text", text: "sandbox unavailable" }] } }));
    });
    await inBox(async (box) => {
      const boxed = { ...box, spawn: (() => Effect.succeed(fake.child)) as SessionSandbox["spawn"] };
      expect(await runBashProof({ box: boxed, plan: plan(box, "/cli/claude", "tcp:127.0.0.1:1"), os: "linux", kind: "tcp", timeoutMs: 20_000 })).toBe("refused");
    });
    expect(fake.lines.map((l) => (JSON.parse(l) as { id?: number }).id)).toEqual([1, undefined, 2]);
  });
});
