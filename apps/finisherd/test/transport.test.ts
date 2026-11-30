import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { Duplex } from "node:stream";
import * as NodeSocket from "@effect/platform-node/NodeSocket";
import { Cause, Effect, Exit, Fiber, Layer, Option, Schema } from "effect";
import { Rpc, RpcGroup, RpcSerialization, RpcServer } from "effect/rpc";
import * as NetAddress from "effect/net/NetAddress";
import type * as Socket from "effect/socket/Socket";
import { SocketServer } from "effect/socket/SocketServer";
import { describe, expect, test } from "vitest";
import { processInfo } from "@finisher/fin-node";
import { ConnectionPeer, Connections, type Peer } from "../src/connections.ts";
import { makeFinProtocol } from "../src/protocol.ts";
import { claimSocketPath, isPeerClose, makeLocalServer, quietPeerClose, withUnixPeer } from "../src/transport.ts";

const socketError = (code: string) => ({ _tag: "SocketError", reason: { _tag: "SocketReadError", cause: { code } } });

describe("isPeerClose", () => {
  test("a peer that went away is a normal close (Unix and Windows codes)", () => {
    for (const code of ["ECONNRESET", "EPIPE", "ENOTCONN", "ERROR_NO_DATA", "ERROR_BROKEN_PIPE"]) {
      expect(isPeerClose(Cause.fail(socketError(code))), code).toBe(true);
    }
    expect(isPeerClose(Cause.fail({ code: "EPIPE" }))).toBe(true);
    expect(isPeerClose(Cause.die(socketError("ECONNRESET")))).toBe(true);
    expect(isPeerClose(Cause.interrupt())).toBe(true);
  });

  test("anything else is still reported", () => {
    expect(isPeerClose(Cause.fail(socketError("EACCES")))).toBe(false);
    expect(isPeerClose(Cause.fail(new Error("boom")))).toBe(false);
    expect(isPeerClose(Cause.die(new Error("boom")))).toBe(false);
    expect(isPeerClose(Cause.fail("ECONNRESET"))).toBe(false);
    expect(isPeerClose(Cause.combine(Cause.fail(socketError("EPIPE")), Cause.die("x")))).toBe(false);
  });
});

describe("quietPeerClose", () => {
  const Echo = RpcGroup.make(Rpc.make("test.echo", { payload: Schema.Struct({ n: Schema.Number }), success: Schema.Unknown }));

  /**
   * The exit of one connection served by the real protocol (`makeFinProtocol`) behind
   * `quietPeerClose`: the client sends a request, and the reply's write is accepted and then
   * fails with `error`, as libuv reports a write to a peer that has gone (the stream emits
   * `error`, which the socket's reader turns into a read error). A failed exit is what
   * NodeSocketServer logs as "Unhandled error in SocketServer".
   */
  const serveOne = async (error: Error): Promise<Exit.Exit<unknown, unknown>> => {
    const stream = new Duplex({ read() {}, write: (_chunk, _encoding, callback) => setImmediate(() => callback(error)) });
    stream.push(`${JSON.stringify({ _tag: "Request", id: "1", tag: "test.echo", payload: { n: 1 }, headers: [] })}\n`);
    let ended!: (exit: Exit.Exit<unknown, unknown>) => void;
    const exit = new Promise<Exit.Exit<unknown, unknown>>((r) => (ended = r));
    const fake = SocketServer.of({
      address: NetAddress.unixPathAddress("fake.sock"),
      run: (handler) =>
        Effect.andThen(
          Effect.flatMap(Effect.exit(Effect.flatMap(NodeSocket.fromDuplex(Effect.succeed(stream)), handler)), (e) => Effect.sync(() => ended(e))),
          Effect.never,
        ) as never,
    });
    const layer = RpcServer.layer(Echo).pipe(
      Layer.provide(Echo.toLayer({ "test.echo": ({ n }) => Effect.succeed({ n }) })),
      Layer.provide(Layer.effect(RpcServer.Protocol)(makeFinProtocol(Echo, new Connections("socket", () => "fake.sock")))),
      Layer.provide(Layer.succeed(SocketServer, quietPeerClose(fake))),
      Layer.provide(RpcSerialization.layerNdjson),
    );
    const fiber = Effect.runFork(Layer.launch(layer));
    try {
      return await exit;
    } finally {
      await Effect.runPromise(Fiber.interrupt(fiber));
    }
  };
  const nodeError = (code: string, errno: number) => Object.assign(new Error(`write ${code}`), { errno, code, syscall: "write" });

  test("a reply to a peer that already left ends the connection quietly", async () => {
    // #1009: macOS fails the reply to a `fin` that closed right after its fire-and-forget
    // `cli.command` with `write ENOTCONN` (errno 57), which reached the log as an unhandled error.
    for (const [code, errno] of [["ENOTCONN", -57], ["EPIPE", -32], ["ECONNRESET", -54]] as const) {
      const exit = await serveOne(nodeError(code, errno));
      expect(Exit.isSuccess(exit), `${code}: ${String(exit)}`).toBe(true);
    }
  });

  test("any other failure still reaches the server's report", async () => {
    const exit = await serveOne(nodeError("EACCES", -13));
    expect(String(exit)).toContain("An error occurred during Read");
  });
});

describe("claimSocketPath", () => {
  // A socket path that does not fit `sun_path` made `listen` fail with a bare `EINVAL` (macOS)
  // after the rest of the start; it is refused first, by name.
  const at = (bytes: number) => `/${"d".repeat(bytes - "/run/fin.sock".length - 1)}/run/fin.sock`;

  test("a path longer than the OS's socket path is SOCKET_PATH_TOO_LONG, before anything else", async () => {
    for (const [platform, max] of [["darwin", 103], ["linux", 107], ["freebsd", 103]] as const) {
      const exit = await Effect.runPromiseExit(claimSocketPath(at(max + 1), platform));
      expect(Exit.isFailure(exit), platform).toBe(true);
      const error = Exit.isFailure(exit) ? Cause.squash(exit.cause) : undefined;
      expect(error, platform).toMatchObject({ code: "SOCKET_PATH_TOO_LONG", details: { path: at(max + 1), bytes: max + 1, max } });
      // At the limit it is claimed (nothing there to remove).
      expect(Exit.isSuccess(await Effect.runPromiseExit(claimSocketPath(at(max), platform))), platform).toBe(true);
    }
    // A pipe name has no such limit here.
    expect(Exit.isSuccess(await Effect.runPromiseExit(claimSocketPath(at(300), "win32")))).toBe(true);
  });

  test.runIf(process.platform === "darwin")("on macOS the resolved path must fit too, which a session is given", async () => {
    // `/tmp` is `/private/tmp`: 8 bytes more in the endpoint a sandboxed `fin` connects to.
    const dir = mkdtempSync("/tmp/fin-sock-");
    try {
      const pad = 103 - 4 - `${dir}//run/fin.sock`.length;
      const path = join(dir, "d".repeat(pad), "run", "fin.sock");
      mkdirSync(dirname(path), { recursive: true });
      expect(Buffer.byteLength(path)).toBe(99);
      const exit = await Effect.runPromiseExit(claimSocketPath(path));
      const error = Exit.isFailure(exit) ? Cause.squash(exit.cause) : undefined;
      expect(error).toMatchObject({ code: "SOCKET_PATH_TOO_LONG", details: { path: realpathSync(dirname(path)) + "/fin.sock", bytes: 107, max: 103 } });
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

// Plan 7D/7E auto modes, Task AM-Q6: a Unix connection carries its peer's pid, as a pipe
// connection does (`pipe.ts`), read from the socket when it is accepted.
describe.runIf(process.platform !== "win32")("the Unix socket's peer", () => {
  test("unix_connection_has_peer_pid", async () => {
    const dir = mkdtempSync(join(tmpdir(), "fin-peer-"));
    const path = join(dir, "fin.sock");
    let child: ReturnType<typeof spawn> | undefined;
    try {
      const { peer, start } = await Effect.runPromise(
        Effect.scoped(
          Effect.gen(function* () {
            const server = yield* makeLocalServer(path);
            // A process of its own connects, once the socket listens.
            child = spawn(process.execPath, ["-e", `require("node:net").connect(${JSON.stringify(path)}); setTimeout(() => {}, 30000)`], { stdio: "ignore" });
            let seen!: (p: Peer | undefined) => void;
            const got = new Promise<Peer | undefined>((r) => (seen = r));
            yield* Effect.forkScoped(server.run(() => Effect.map(Effect.serviceOption(ConnectionPeer), (p) => seen(Option.getOrUndefined(p)))));
            const peer = yield* Effect.promise(() => got);
            const start = processInfo(child.pid!)?.start;
            // The listener closes with the scope once its connections end.
            child.kill();
            return { peer, start };
          }),
        ),
      );
      // The start time is pinned when the connection is accepted (review B1): a peer that exits
      // and leaves its socket to another process is not mistaken for a live one.
      expect(start).toEqual(expect.any(String));
      expect(peer).toEqual({ pid: child!.pid, start });
      expect(peer?.pid).not.toBe(process.pid);
    } finally {
      child?.kill();
      rmSync(dir, { recursive: true, force: true });
    }
  });

  /** The `ConnectionPeer` one accepted connection gets when its peer pid is read by `read`. */
  async function peerVia(read: (fd: number) => number): Promise<Peer | undefined> {
    const conn = { _handle: { fd: 7 } };
    const fake = SocketServer.of({
      address: NetAddress.unixPathAddress("fake.sock"),
      run: (handler) => Effect.flatMap(Effect.provideService(handler({} as Socket.Socket), NodeSocket.NetSocket, conn as never), () => Effect.never) as never,
    });
    let seen!: (p: Peer | undefined) => void;
    const got = new Promise<Peer | undefined>((r) => (seen = r));
    return Effect.runPromise(
      Effect.scoped(
        Effect.gen(function* () {
          yield* Effect.forkScoped(withUnixPeer(fake, read).run(() => Effect.map(Effect.serviceOption(ConnectionPeer), (p) => seen(Option.getOrUndefined(p)))));
          return yield* Effect.promise(() => got);
        }),
      ),
    );
  }

  test("a peer in another PID namespace is marked, not dropped", async () => {
    // #252: SO_PEERCRED reports pid 0 for a Linux peer whose pid is invisible from finisherd's
    // PID namespace; fin-node refuses it as "no peer process". Either way the connection says so.
    expect(await peerVia(() => 0)).toEqual({ otherNamespace: true });
    const zero = () => {
      throw new Error("the socket's peer cannot be read: the socket has no peer process");
    };
    expect(await peerVia(zero)).toEqual({ otherNamespace: true });
    // A peer that cannot be read for another reason carries no peer at all (`noPeer`).
    const broken = () => {
      throw new Error("the socket's peer cannot be read: Bad file descriptor (os error 9)");
    };
    expect(await peerVia(broken)).toBeUndefined();
    // A readable pid keeps its start, pinned at accept.
    expect(await peerVia(() => process.pid)).toEqual({ pid: process.pid, start: processInfo(process.pid)!.start });
  });
});
