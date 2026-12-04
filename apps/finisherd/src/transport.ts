// RPC transports (plan decision 5): NDJSON over the local socket/pipe and over a ticketed
// WebSocket on 127.0.0.1 (`upgrade.ts`, 5A Task 6).
//
// Residual (AM-Q6, #252): a local peer is named by its pid and the start read at accept, so a
// pid reused between the client's `connect` and that read (on Windows the pipe's pending queue
// widens the gap) is taken for the new process. On Linux 6.5+ a pidfd (`SO_PEERPIDFD`, through
// fin-node, not built) would close it; on macOS it stays open (`LOCAL_PEERTOKEN` looks up the
// socket's stored pid at query time, so a recycled pid yields the new process's token).
import { chmodSync, existsSync, realpathSync, rmSync } from "node:fs";
import { connect } from "node:net";
import { basename, dirname, join } from "node:path";
import * as NodeSocket from "@effect/platform-node/NodeSocket";
import * as NodeSocketServer from "@effect/platform-node/NodeSocketServer";
import { FinRpcs } from "@finisher/contracts";
import { processStartTime, unixPeerPid } from "@finisher/fin-node";
import { Effect, Layer, Option } from "effect";
import { RpcSerialization, RpcServer } from "effect/rpc";
import { SocketServer } from "effect/socket/SocketServer";
import { ServerStartError, startFailure } from "./config.ts";
import { ConnectionPeer, type Connections, ConnectionsTag } from "./connections.ts";
import { HandlersLive } from "./handlers.ts";
import { makePipeSocketServer, type PipeServerOptions } from "./pipe.ts";
import { makeFinProtocol } from "./protocol.ts";
import { maxSocketPathBytes } from "./socket-path.ts";

/** One server per server-data: a live finisherd already owns the socket. */
function serverRunning(socket: string): ServerStartError {
  return new ServerStartError("SERVER_RUNNING", `another finisherd is already serving ${socket}`);
}

/** Resolves true if something accepts a connection on `path` within `timeoutMs`. */
export function isLive(path: string, timeoutMs = 1000): Promise<boolean> {
  return new Promise((resolve) => {
    const conn = connect({ path });
    const done = (live: boolean) => {
      clearTimeout(timer);
      conn.destroy();
      resolve(live);
    };
    const timer = setTimeout(() => done(false), timeoutMs);
    conn.once("connect", () => done(true));
    conn.once("error", () => done(false));
  });
}

export { maxSocketPathBytes };

/**
 * Makes `path` available for listening: fails if a live server answers on it, otherwise
 * removes a stale Unix socket file. A path that cannot fit a socket address is
 * `SOCKET_PATH_TOO_LONG` (`listen` would fail with a bare `EINVAL` on macOS, whose deep
 * `TMPDIR` makes a server data under it likely). On Windows there is nothing to claim: named
 * pipes vanish with their owner, the server lock already refused a second server of this server data, and
 * a pipe of the same name that exists anyway is a squatter the native listener's first
 * instance refuses (`PIPE_SQUATTED`, `pipe.ts`).
 */
export const claimSocketPath = (
  path: string,
  platform: NodeJS.Platform = process.platform,
): Effect.Effect<void, ServerStartError> => {
  if (platform === "win32") return Effect.void;
  // macOS: a sandboxed session is given the resolved path (`/tmp` is `/private/tmp`), which
  // must fit as well.
  const checked = platform === "darwin" ? resolvedSocketPath(path) : path;
  const long = [path, checked].find((p) => Buffer.byteLength(p) > maxSocketPathBytes(platform));
  if (long !== undefined) {
    return Effect.fail(
      new ServerStartError(
        "SOCKET_PATH_TOO_LONG",
        `the socket path ${long} is ${Buffer.byteLength(long)} bytes; this OS allows ${maxSocketPathBytes(platform)}`,
        { path: long, bytes: Buffer.byteLength(long), max: maxSocketPathBytes(platform) },
        "use a server data folder with a shorter path",
      ),
    );
  }
  return Effect.flatMap(
    Effect.promise(() => (existsSync(path) ? isLive(path) : Promise.resolve(false))),
    (live) => (live ? Effect.fail(serverRunning(path)) : Effect.try({ try: () => rmSync(path, { force: true }), catch: startFailure })),
  );
};

/** `path` with its folder resolved (the socket itself may not exist yet); as given when the folder cannot be. */
function resolvedSocketPath(path: string): string {
  try {
    return join(realpathSync(dirname(path)), basename(path));
  } catch {
    return path;
  }
}

/**
 * fin-node's `unixPeerPid` error for a peer whose pid the kernel reports as 0 (`peer.rs`
 * `positive`). Matched by its text: prefer a structured native result when the fin-node binding
 * next changes.
 */
const NO_PEER_PROCESS = /no peer process/;

/**
 * The pid of `conn`'s peer (SO_PEERCRED: the process that connected; LOCAL_PEERPID: the last
 * process to use the peer's end, `withUnixPeer`); none when it cannot be read.
 * `"otherNamespace"`: the kernel reported pid 0, which SO_PEERCRED does for a Linux peer whose pid
 * is invisible from `finisherd`'s PID namespace, #252.
 */
function peerPidOf(conn: unknown, read: (fd: number) => number): number | "otherNamespace" | undefined {
  const fd = (conn as { _handle?: { fd?: unknown } } | undefined)?._handle?.fd;
  if (typeof fd !== "number" || fd < 0) return undefined;
  try {
    const pid = read(fd);
    return pid === 0 ? "otherNamespace" : pid;
  } catch (e) {
    return NO_PEER_PROCESS.test(String((e as { message?: unknown } | null)?.message)) ? "otherNamespace" : undefined;
  }
}

/**
 * `server` whose connections carry their peer's pid and start as `ConnectionPeer`, as a pipe
 * connection does (`pipe.ts`): read from the accepted socket before anything else (plan 7D/7E auto modes,
 * Task AM-Q6; the agent-process check, `agent/cli-lineage.ts`). Linux records the peer at
 * `connect`: a socket handed to another process keeps its connector's identity. macOS reports
 * the last process to use the peer's end (send, receive, poll): the connector, unless it handed the
 * socket over before this read and the receiver has used it since, in which case the receiver is
 * the one pinned and checked. Read once, so no later handover changes the pin, and before any
 * request is answered, so any reply on the connection comes after the pin.
 */
export function withUnixPeer(server: SocketServer["Service"], read: (fd: number) => number = unixPeerPid): SocketServer["Service"] {
  return SocketServer.of({
    address: server.address,
    run: (handler) =>
      server.run((socket) =>
        Effect.flatMap(Effect.serviceOption(NodeSocket.NetSocket), (net) => {
          const pid = peerPidOf(Option.getOrUndefined(net), read);
          if (pid === undefined) return handler(socket);
          if (pid === "otherNamespace") return Effect.provideService(handler(socket), ConnectionPeer, { otherNamespace: true });
          // Pinned now (review B1): a peer that exits and leaves its socket to another process
          // is not taken for a live one later (`agent/cli-lineage.ts`).
          const start = processStartTime(pid);
          return Effect.provideService(handler(socket), ConnectionPeer, { pid, ...(start === null ? {} : { start }) });
        }),
      ),
  });
}

/**
 * Unix socket server at `path`. The socket is created under umask 0177 (so it is 0600 from
 * the start) and chmod'ed 0600 again once listening; `EADDRINUSE` means `SERVER_RUNNING`. Each
 * connection carries its peer's pid (`withUnixPeer`).
 */
export const makeLocalSocketServer = (path: string, platform: NodeJS.Platform = process.platform) =>
  Effect.acquireUseRelease(
    Effect.sync(() => (platform === "win32" ? undefined : process.umask(0o177))),
    () =>
      NodeSocketServer.make({ path }).pipe(
        Effect.mapError((e) =>
          (e.reason as { cause?: { code?: unknown } }).cause?.code === "EADDRINUSE"
            ? serverRunning(path)
            : startFailure((e.reason as { cause?: unknown }).cause ?? e),
        ),
        Effect.tap(() =>
          Effect.try({
            try: () => {
              if (platform !== "win32") chmodSync(path, 0o600);
            },
            catch: startFailure,
          }),
        ),
        Effect.map((server) => withUnixPeer(server)),
      ),
    (previous) =>
      Effect.sync(() => {
        if (previous !== undefined) process.umask(previous);
      }),
  );

/**
 * The local listener: on Windows the native pipe listener (`pipe.ts`, Task 11: its own
 * security descriptor, first instance, remote clients rejected, peers checked), elsewhere the
 * Unix socket. `onRefused`: a pipe client disconnected before its first byte.
 */
export const makeLocalServer = (
  path: string,
  options: Pick<PipeServerOptions, "onRefused" | "onAllow"> = {},
  platform: NodeJS.Platform = process.platform,
) => (platform === "win32" ? makePipeSocketServer(path, options) : makeLocalSocketServer(path, platform));

/**
 * Error codes of a peer that went away while the server was reading or writing (Unix, Windows pipes).
 * `ENOTCONN`: macOS fails a write that races the peer's close with it rather than `EPIPE` (#1009:
 * `write ENOTCONN` on a reply to a `fin` that had already left). fin-node's pipe listener reports
 * every Windows peer-gone error (109, 232, 233) as `ERROR_BROKEN_PIPE`.
 */
const PEER_GONE = new Set([
  "ECONNRESET",
  "EPIPE",
  "ENOTCONN",
  "ERR_STREAM_PREMATURE_CLOSE",
  "ERROR_NO_DATA",
  "ERROR_BROKEN_PIPE",
]);

/**
 * True when every reason of `cause` is an interrupt or a read/write error of a peer that closed its end:
 * `fin` writes its `cli.command` and leaves without reading the reply, so the reply meets a closed socket.
 * That is a normal close, not an error worth a stack trace in the log.
 */
export function isPeerClose(cause: { readonly reasons: ReadonlyArray<unknown> }): boolean {
  const codeOf = (e: unknown): unknown => {
    const err = e as { code?: unknown; cause?: { code?: unknown }; reason?: { cause?: { code?: unknown } } } | null;
    return err?.reason?.cause?.code ?? err?.cause?.code ?? err?.code;
  };
  return (
    cause.reasons.length > 0 &&
    cause.reasons.every((r) => {
      // The protocol's read loop dies with the `SocketError` (a defect), a write fails with it.
      const reason = r as { _tag?: string; error?: unknown; defect?: unknown };
      if (reason._tag === "Interrupt") return true;
      const code = codeOf(reason._tag === "Die" ? reason.defect : reason.error);
      return (reason._tag === "Fail" || reason._tag === "Die") && typeof code === "string" && PEER_GONE.has(code);
    })
  );
}

/** `server` whose connections end quietly when the peer simply goes away ([`isPeerClose`]). */
export function quietPeerClose(server: SocketServer["Service"]): SocketServer["Service"] {
  return SocketServer.of({
    address: server.address,
    run: (handler) =>
      server.run((socket) => Effect.catchCause(handler(socket), (cause) => (isPeerClose(cause) ? Effect.void : Effect.failCause(cause)))),
  });
}

/**
 * `FinRpcs` served over one `SocketServer` with NDJSON framing (`protocol.ts`), by handlers of its
 * own that know the transport's `connections` (5A Decision 12); sources and actors come from each
 * call's principal (Decision 27), not from the transport. `fresh`: layers are memoized by
 * reference, so a shared `HandlersLive` would serve both transports with the first one's
 * connections.
 */
export function serveRpc(server: SocketServer["Service"], connections: Connections) {
  return RpcServer.layer(FinRpcs).pipe(
    Layer.provide(Layer.fresh(HandlersLive).pipe(Layer.provide(Layer.succeed(ConnectionsTag, connections)))),
    // Each transport needs its own protocol.
    Layer.provide(Layer.effect(RpcServer.Protocol)(makeFinProtocol(FinRpcs, connections))),
    Layer.provide(Layer.succeed(SocketServer, connections.transport === "ws" || connections.transport === "wss" ? server : quietPeerClose(server))),
    Layer.provide(RpcSerialization.layerNdjson),
  );
}
