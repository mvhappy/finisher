// Remote ingest, Task 6 (plan 2026-11-28-remote-ingest): the chunk route `PUT|HEAD
// /ingest/<sessionId>` on a listener (`upgrade.ts`'s `ingest` handler beside `media`). Every
// check runs before a body is read (Host, Origin, the token bound to its session, the project
// open, the headers, the caps), a refused unread body closes the socket, a body streams into
// fin-node's chunk writer and is cut by the stall and minimum-rate rules, never by the listener's
// request timeout. The sessions are `IngestApi`'s over a real control store and staging root;
// the volumes are fakes and the body clock is a test clock moved by hand (no wall-clock waits).
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync } from "node:fs";
import { Agent, type IncomingHttpHeaders, type IncomingMessage, request, type ServerResponse } from "node:http";
import { Agent as HttpsAgent, request as httpsRequest } from "node:https";
import { connect as netConnect, type Socket } from "node:net";
import { connect as tlsConnect } from "node:tls";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { INGEST_DEFAULTS, INGEST_MIN_RATE, INGEST_STALL_MS, MAX_INGEST_STREAMS, type Principal, SCOPES } from "@finisher/contracts";
import { blake3Hex, generateIdentityKey, ingestDiscard, ingestOpen, ingestPlacedName, ingestResume, ingestWrite, selfSignedCert } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type ControlStore, openControlStore } from "../../src/control/db.ts";
import { finErrorRaw } from "../../src/errors.ts";
import { IngestApi } from "../../src/ingest/api.ts";
import { BodyWatch, IngestFlights, type IngestHttpDeps, isIngestRequest, makeIngestHttp, MAX_INGEST_PER_DEVICE } from "../../src/ingest/http.ts";
import { IngestStore } from "../../src/ingest/store.ts";
import { IngestSweeper } from "../../src/ingest/sweep.ts";
import { revokeDevice } from "../../src/auth/revoke.ts";
import type { Audit } from "../../src/control/audit.ts";
import { IngestTokens } from "../../src/ingest/tokens.ts";
import { loopbackPolicy } from "../../src/http/policy.ts";
import { makeTicketedWebSocketServer } from "../../src/upgrade.ts";
import { until } from "../support/jobs.ts";

const MIB = 1 << 20;
const GIB = 2 ** 30;
const ORIGIN = "https://app.example.test";
const PROJECT = "01project0000000000000000p";
const device = (n: number): Principal => ({ kind: "device", id: `01device${String(n).padStart(18, "0")}`, scopes: [...SCOPES], projects: "*", branches: "*", human: true });
const DEV_A = device(1);
const DEV_B = device(2);

/** An MP4 head and random bytes: what the first chunk's sniff takes as media. */
function media(size: number): Buffer {
  const head = Buffer.from("000000186674797069736f6d0000020069736f6d69736f32", "hex");
  return Buffer.concat([head, randomBytes(size - head.length)]);
}
const hashOf = (b: Buffer) => `blake3:${blake3Hex(b)}`;

let tmp: string;
const scopes: Scope.Closeable[] = [];
const sockets: Array<{ destroy(): unknown }> = [];

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "ingest-http-")));
});

afterEach(async () => {
  for (const s of sockets.splice(0)) s.destroy();
  for (const s of scopes.splice(0)) await Effect.runPromise(Scope.close(s, Exit.void));
  for (const c of controls.splice(0)) await c.close();
  rmSync(tmp, { recursive: true, force: true });
});
const controls: ControlStore[] = [];

interface Got {
  readonly status: number;
  readonly headers: IncomingHttpHeaders;
  readonly body: Buffer;
  readonly socket: Socket;
  readonly reused: boolean;
}

interface Session {
  readonly session: string;
  readonly token: string;
  readonly bytes: Buffer;
}

interface RigOptions {
  readonly chunkBytes?: number;
  readonly tls?: boolean;
  readonly headersTimeoutMs?: number;
  readonly keepAliveTimeoutMs?: number;
  readonly maxStreams?: number;
  readonly stallMs?: number;
  /** The listener's front (`onRequest`); none: the default plain answer. */
  readonly onRequest?: (req: IncomingMessage, res: ServerResponse) => void;
  /** fin-node's chunk writer and staging reopen, or a test's in their place. */
  readonly write?: typeof ingestWrite;
  readonly resume?: typeof ingestResume;
  /** The sessions the route sees, over the rig's `IngestApi`. */
  readonly sessions?: (api: IngestApi) => IngestHttpDeps["sessions"];
}

/** The ticks the body watch registered (the route's `every`), run by hand. */
type Ticker = () => void;

async function rig(o: RigOptions = {}) {
  const serverData = join(tmp, `sd${controls.length}`);
  mkdirSync(serverData, { mode: 0o700 });
  const stagingDir = join(serverData, "ingest");
  mkdirSync(stagingDir, { mode: 0o700 });
  const projectDir = join(tmp, `Project${controls.length}`);
  mkdirSync(projectDir);
  const clock = { now: 1_800_000_000_000 };
  const control = openControlStore(serverData, { serverId: "sid-1", checkpoint: false, clock: () => clock.now });
  controls.push(control);
  const store = new IngestStore(control.db, () => clock.now);
  const tokens = new IngestTokens();
  const live = new Set([DEV_A.id, DEV_B.id]);
  const logs: string[] = [];
  const api = new IngestApi({
    control,
    store,
    tokens,
    stagingDir,
    settings: () => ({ ...INGEST_DEFAULTS, chunkBytes: o.chunkBytes ?? MIB }),
    now: () => clock.now,
    volume: async () => ({ free: 4096 * GIB, total: 8192 * GIB, dev: "1" }),
    storageOf: async () => "local",
    rootIdentity: async () => ({ dev: 7n, ino: 42n }),
    fingerprintAt: async () => {
      throw Object.assign(new Error("gone"), { code: "FILE_NOT_FOUND" });
    },
    placedName: ingestPlacedName,
    staging: { open: ingestOpen, discard: ingestDiscard, resume: o.resume ?? ingestResume },
    deviceLive: (id) => live.has(id),
    audit: { append: () => undefined },
    log: (m) => void logs.push(m),
  });
  const open = new Set([PROJECT]);
  const placing: string[] = [];
  const tickers = new Set<Ticker>();
  const watches = new Map<string, BodyWatch>();
  const flights = new IngestFlights();
  let port = 0;
  const policy = loopbackPolicy(() => port, () => [ORIGIN]);
  const handler = makeIngestHttp(
    {
      sessions: o.sessions?.(api) ?? api,
      write: o.write ?? ingestWrite,
      projectOpen: (id) => open.has(id),
      flights,
      onPlacing: (s) => void placing.push(s),
      now: () => clock.now,
      every: (_ms, f) => {
        tickers.add(f);
        return () => void tickers.delete(f);
      },
      ...(o.stallMs === undefined ? {} : { stallMs: o.stallMs }),
      ...(o.maxStreams === undefined ? {} : { maxStreams: o.maxStreams }),
      log: (m) => void logs.push(m),
      onBody: (s, w) => void watches.set(s, w),
    },
    policy,
  );
  const scope = Effect.runSync(Scope.make());
  scopes.push(scope);
  const identity = o.tls === true ? generateIdentityKey() : undefined;
  const tls = identity === undefined ? undefined : { key: identity.pem, cert: selfSignedCert(identity.pem, ["127.0.0.1"], 2) };
  const built = await Effect.runPromise(
    Scope.provide(
      makeTicketedWebSocketServer({
        check: () => ({ ok: false, status: 401, reason: "badTicket" }),
        maxPayload: 1024,
        policy,
        ingest: handler,
        ...(o.headersTimeoutMs === undefined ? {} : { headersTimeoutMs: o.headersTimeoutMs }),
        ...(o.keepAliveTimeoutMs === undefined ? {} : { keepAliveTimeoutMs: o.keepAliveTimeoutMs }),
        ...(o.onRequest === undefined ? {} : { onRequest: o.onRequest }),
        ...(tls === undefined ? {} : { tls }),
      }),
      scope,
    ),
  );
  port = built.port;
  let connections = 0;
  built.http.on(tls === undefined ? "connection" : "secureConnection", () => connections++);
  const answers: Got[] = [];

  /**
   * A request over `agent` (a fresh socket without one); the answer, read whole. A body is sent
   * as a careful client does, after `100 Continue`: a refusal before the body closes the socket,
   * and a body still being written into a closed socket would reset it under the answer.
   */
  const call = (method: string, path: string, headers: Record<string, string>, body?: Buffer, agent?: Agent): Promise<Got> =>
    new Promise<Got>((resolve, reject) => {
      const send = tls === undefined ? request : httpsRequest;
      let socket: Socket | undefined;
      const expect = body !== undefined && body.length > 0 ? { expect: "100-continue" } : {};
      const req = send({ host: "127.0.0.1", port, method, path, headers: { host: `127.0.0.1:${port}`, ...expect, ...headers }, agent: agent ?? false, rejectUnauthorized: false }, (res) => {
        const chunks: Buffer[] = [];
        res.on("data", (c: Buffer) => chunks.push(c));
        res.on("end", () => {
          const got = { status: res.statusCode ?? 0, headers: res.headers, body: Buffer.concat(chunks), socket: socket!, reused: req.reusedSocket };
          answers.push(got);
          resolve(got);
        });
        res.on("error", reject);
      });
      req.on("socket", (s) => (socket = s as Socket));
      req.on("error", reject);
      if ("expect" in expect) {
        req.on("continue", () => req.end(body));
        req.flushHeaders();
      } else req.end(body);
    });

  const begin = async (p: Principal, bytes: Buffer, name = "clip.mp4"): Promise<Session> => {
    const r = await Effect.runPromise(api.begin(p, { projectId: PROJECT, name, bytes: bytes.length, contentHash: hashOf(bytes) }, { id: PROJECT, dir: projectDir }));
    if (r.kind !== "session") throw new Error("expected a session");
    return { session: r.session, token: r.token, bytes };
  };

  /** The headers of the chunk `[offset, offset + len)` of `s`. */
  const chunkHeaders = (s: Session, offset: number, len: number, over: Record<string, string> = {}): Record<string, string> => ({
    "ingest-token": s.token,
    "ingest-offset": String(offset),
    "ingest-chunk-hash": hashOf(s.bytes.subarray(offset, offset + len)),
    "content-type": "application/octet-stream",
    "content-length": String(len),
    ...over,
  });

  const put = (s: Session, offset: number, len: number, agent?: Agent, over: Record<string, string> = {}) =>
    call("PUT", `/ingest/${s.session}`, chunkHeaders(s, offset, len, over), s.bytes.subarray(offset, offset + len), agent);
  const head = (s: Session, agent?: Agent, token = s.token) => call("HEAD", `/ingest/${s.session}`, { "ingest-token": token }, undefined, agent);

  /** A PUT whose body the test writes piece by piece; `result` is its answer or the error that ended it. */
  const hold = (s: Session, offset: number, len: number) => {
    const send = tls === undefined ? request : httpsRequest;
    let resolve!: (g: { status: number } | Error) => void;
    const result = new Promise<{ status: number } | Error>((r) => (resolve = r));
    const req = send({ host: "127.0.0.1", port, method: "PUT", path: `/ingest/${s.session}`, headers: { host: `127.0.0.1:${port}`, ...chunkHeaders(s, offset, len) }, agent: false, rejectUnauthorized: false }, (res) => {
      res.resume();
      res.on("end", () => resolve({ status: res.statusCode ?? 0 }));
      res.on("error", (e) => resolve(e));
    });
    req.on("error", (e) => resolve(e));
    req.flushHeaders();
    sockets.push(req);
    return { req, result };
  };

  /** A raw socket to the listener (plain or TLS). */
  const raw = async (): Promise<Socket> => {
    const s = tls === undefined ? netConnect(port, "127.0.0.1") : tlsConnect({ port, host: "127.0.0.1", rejectUnauthorized: false });
    sockets.push(s);
    await once(s, tls === undefined ? "connect" : "secureConnect");
    return s;
  };

  /** Moves the body clock by `ms` in steps of a second, ticking the watches at each. */
  const advance = (ms: number) => {
    for (let t = 0; t < ms; t += 1000) {
      clock.now += 1000;
      for (const f of [...tickers]) f();
    }
  };

  const agent = () => {
    const a = tls === undefined ? new Agent({ keepAlive: true, maxSockets: 1 }) : new HttpsAgent({ keepAlive: true, maxSockets: 1, rejectUnauthorized: false });
    sockets.push(a);
    return a as Agent;
  };

  const staged = (s: Session) => join(stagingDir, s.session, "data");
  return { api, store, tokens, live, open, placing, flights, watches, tickers, clock, logs, answers, call, begin, put, head, hold, raw, advance, agent, staged, chunkHeaders, port: () => port, connections: () => connections, built };
}

type Rig = Awaited<ReturnType<typeof rig>>;

/** Reads a raw socket until it closes; the text it got. */
async function readAll(s: Socket): Promise<string> {
  const chunks: Buffer[] = [];
  s.on("data", (c: Buffer) => chunks.push(c));
  s.on("error", () => undefined);
  if (!s.destroyed) await once(s, "close");
  return Buffer.concat(chunks).toString("latin1");
}

/** The error JSON of an answer. */
const errorOf = (g: Got) => (JSON.parse(g.body.toString("utf8")) as { error: { code: string; details: Record<string, unknown> } }).error;

/** Uploads all of `s` in order over `agent`; the answers. */
async function upload(r: Rig, s: Session, chunk: number, agent?: Agent): Promise<Got[]> {
  const out: Got[] = [];
  for (let at = 0; at < s.bytes.length; at += chunk) out.push(await r.put(s, at, Math.min(chunk, s.bytes.length - at), agent));
  return out;
}

describe("the chunk route", () => {
  test("put_in_order_to_the_end", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB + MIB / 2));
    const answers = await upload(r, s, MIB);
    expect(answers.map((a) => [a.status, a.headers["ingest-offset"], a.headers["ingest-state"]])).toEqual([
      [204, String(MIB), undefined],
      [204, String(2 * MIB), undefined],
      [202, String(s.bytes.length), "placing"],
    ]);
    for (const a of answers) expect([a.headers["cache-control"], a.headers["x-content-type-options"]]).toEqual(["no-store", "nosniff"]);
    expect(r.store.get(s.session)).toMatchObject({ state: "placing", offset: s.bytes.length });
    expect(r.placing).toEqual([s.session]);
    expect(readFileSync(r.staged(s)).equals(s.bytes)).toBe(true);
  });

  test("chunks_share_one_kept_alive_connection", { timeout: 120_000 }, async () => {
    const r = await rig({ chunkBytes: 16 * MIB });
    const s = await r.begin(DEV_A, media(40 * MIB));
    const agent = r.agent();
    const answers = await upload(r, s, 16 * MIB, agent);
    expect(answers.map((a) => a.status)).toEqual([204, 204, 202]);
    expect(answers.map((a) => a.reused)).toEqual([false, true, true]);
    for (const a of answers) expect(a.headers.connection).not.toBe("close");
    expect(new Set(answers.map((a) => a.socket)).size).toBe(1);
    expect(r.connections()).toBe(1);
  });

  test("kept_alive_next_request_rechecks_token", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(3 * MIB));
    const agent = r.agent();
    expect((await r.put(s, 0, MIB, agent)).status).toBe(204);
    // The device is revoked between chunks: its tokens go with its tickets (`Tickets.onDrop`).
    r.live.delete(DEV_A.id);
    const next = await r.put(s, MIB, MIB, agent);
    expect([next.status, next.reused]).toEqual([404, true]);
    expect(r.store.get(s.session)?.offset).toBe(MIB);
  });

  test("idle_kept_alive_socket_closed", async () => {
    const r = await rig({ keepAliveTimeoutMs: 200 });
    const s = await r.begin(DEV_A, media(2 * MIB));
    const agent = r.agent();
    const got = await r.head(s, agent);
    expect(got.status).toBe(204);
    // The server closes it after its keep-alive timeout, not the client.
    if (!got.socket.destroyed) await once(got.socket, "close");
    expect(got.socket.destroyed).toBe(true);
  });

  test("refused_unread_body_closes_socket", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    const sock = await r.raw();
    // A wrong token, a whole chunk declared: refused before its body, and the socket closed.
    sock.write(`PUT /ingest/${s.session} HTTP/1.1\r\nHost: 127.0.0.1:${r.port()}\r\nIngest-Token: ${"x".repeat(43)}\r\nIngest-Offset: 0\r\nIngest-Chunk-Hash: ${hashOf(s.bytes.subarray(0, MIB))}\r\nContent-Type: application/octet-stream\r\nContent-Length: ${MIB}\r\n\r\n`);
    sock.write(s.bytes.subarray(0, 1000));
    const text = await readAll(sock);
    expect(text).toMatch(/^HTTP\/1\.1 404 /);
    expect(text.toLowerCase()).toContain("connection: close");
    expect(r.store.get(s.session)?.offset).toBe(0);
  });

  test("head_reports_offset", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    const first = await r.head(s);
    expect([first.status, first.headers["ingest-offset"], first.headers["ingest-state"], first.body.length]).toEqual([204, "0", "open", 0]);
    await r.put(s, 0, MIB);
    expect((await r.head(s)).headers["ingest-offset"]).toBe(String(MIB));
    expect((await r.head(s)).headers["cache-control"]).toBe("no-store");
  });

  test("slow_chunk_over_30s_completes", { timeout: 120_000 }, async () => {
    const r = await rig({ chunkBytes: 4 * MIB });
    const s = await r.begin(DEV_A, media(4 * MIB));
    const h = r.hold(s, 0, 4 * MIB);
    // 100 KiB a second (on the body clock) for 41 s: above the minimum rate, never stalled.
    const step = 100 * 1024;
    for (let at = 0; at < s.bytes.length; at += step) {
      const end = Math.min(at + step, s.bytes.length);
      h.req.write(s.bytes.subarray(at, end));
      await until(() => (r.watches.get(s.session)?.received ?? 0) >= end);
      if (end < s.bytes.length) r.advance(1000);
    }
    h.req.end();
    expect(await h.result).toEqual({ status: 202 });
    expect(r.clock.now - 1_800_000_000_000).toBeGreaterThanOrEqual(30_000);
  });

  test("stalled_body_cut_at_ingest_stall_ms", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    const h = r.hold(s, 0, MIB);
    h.req.write(s.bytes.subarray(0, 64 * 1024));
    await until(() => (r.watches.get(s.session)?.received ?? 0) >= 64 * 1024);
    r.advance(INGEST_STALL_MS - 1000);
    expect(h.req.destroyed).toBe(false);
    r.advance(1000);
    expect(await h.result).toBeInstanceOf(Error);
    await until(() => !r.flights.busy(s.session));
    expect(statSync(r.staged(s)).size).toBe(0);
    expect((await r.head(s)).headers["ingest-offset"]).toBe("0");
  });

  test("under_min_rate_cut", async () => {
    // The stall rule out of the way: a body that trickles a byte every few seconds.
    const r = await rig({ stallMs: 10 * 60_000 });
    const s = await r.begin(DEV_A, media(2 * MIB));
    const h = r.hold(s, 0, MIB);
    let settled = false;
    void h.result.then(() => (settled = true));
    let sent = 0;
    for (let i = 0; i < 30 && !settled; i++) {
      h.req.write(s.bytes.subarray(sent, sent + 1024));
      sent += 1024;
      await until(() => settled || (r.watches.get(s.session)?.received ?? 0) >= sent);
      r.advance(3000);
    }
    expect(await h.result).toBeInstanceOf(Error);
    await until(() => !r.flights.busy(s.session));
    expect(statSync(r.staged(s)).size).toBe(0);
  });

  test("headers_still_time_out_at_10s", async () => {
    const r = await rig({ headersTimeoutMs: 300 });
    const s = await r.begin(DEV_A, media(2 * MIB));
    // A socket that never finishes its headers is cut.
    const idle = await r.raw();
    idle.write(`HEAD /ingest/${s.session} HTTP/1.1\r\nHost: 127.0.0.1:${r.port()}\r\n`);
    expect(await readAll(idle)).not.toMatch(/^HTTP\/1\.1 2/);
    // So is one whose token checked out on a first request (it left the pre-upgrade pool), on its next.
    const kept = await r.raw();
    const first = new Promise<string>((resolve) => {
      let text = "";
      const onData = (c: Buffer) => {
        text += c.toString("latin1");
        if (text.includes("\r\n\r\n")) {
          kept.off("data", onData);
          resolve(text);
        }
      };
      kept.on("data", onData);
    });
    kept.write(`HEAD /ingest/${s.session} HTTP/1.1\r\nHost: 127.0.0.1:${r.port()}\r\nIngest-Token: ${s.token}\r\n\r\n`);
    expect(await first).toMatch(/^HTTP\/1\.1 204 /);
    kept.write(`HEAD /ingest/${s.session} HTTP/1.1\r\nHost: 127.0.0.1:${r.port()}\r\n`);
    await readAll(kept);
    expect(kept.destroyed).toBe(true);
  });

  test("served_socket_front_body_cut_at_timeout", async () => {
    // A front that reads a request's whole body before it answers, as the HTTP front's `readBody`.
    const front = (req: IncomingMessage, res: ServerResponse) => {
      req.resume();
      req.on("end", () => res.end("ok"));
    };
    const r = await rig({ headersTimeoutMs: 300, onRequest: front });
    const s = await r.begin(DEV_A, media(2 * MIB));
    // A served request takes the socket out of the pre-upgrade pool and its timer.
    const sock = await r.raw();
    const first = new Promise<string>((resolve) => {
      let text = "";
      const onData = (c: Buffer) => {
        text += c.toString("latin1");
        if (text.includes("\r\n\r\n")) {
          sock.off("data", onData);
          resolve(text);
        }
      };
      sock.on("data", onData);
    });
    sock.write(`HEAD /ingest/${s.session} HTTP/1.1\r\nHost: 127.0.0.1:${r.port()}\r\nIngest-Token: ${s.token}\r\n\r\n`);
    expect(await first).toMatch(/^HTTP\/1\.1 204 /);
    // Then a front request on it whose body never comes whole: cut at the timeout, not held.
    sock.write(`POST /rpc HTTP/1.1\r\nHost: 127.0.0.1:${r.port()}\r\nContent-Type: application/json\r\nContent-Length: 1000\r\n\r\n{`);
    expect(await readAll(sock)).not.toMatch(/HTTP\/1\.1 200 /);
    expect(sock.destroyed).toBe(true);
  });

  test("cancel_during_chunk_leaves_no_staging", async () => {
    const r = await rig();
    // A body that ends whole after the cancel, and one cut after it.
    for (const finish of ["end", "cut"] as const) {
      const s = await r.begin(DEV_A, media(2 * MIB));
      const h = r.hold(s, 0, MIB);
      h.req.write(s.bytes.subarray(0, 64 * 1024));
      await until(() => (r.watches.get(s.session)?.received ?? 0) >= 64 * 1024);
      // The chunk holds the staging: the cancel's discard is refused then (`INGEST_BUSY`).
      expect(await Effect.runPromise(r.api.cancel(DEV_A, s.session))).toEqual({ session: s.session, cancelled: true });
      expect(existsSync(dirname(r.staged(s)))).toBe(true);
      if (finish === "end") {
        h.req.end(s.bytes.subarray(64 * 1024, MIB));
        expect(await h.result).toEqual({ status: 404 });
      } else {
        h.req.destroy();
        await h.result;
      }
      // Once the request is over, the ended session's staging goes.
      await until(() => !existsSync(dirname(r.staged(s))));
      expect(r.store.get(s.session)?.state).toBe("cancelled");
    }
  });

  test("restart_with_short_staging_fails_session", async () => {
    // fin-node no longer holds the staging (a restart), and the file there is shorter than the offset.
    let first = true;
    const write: typeof ingestWrite = (...a) => {
      if (!first) return ingestWrite(...a);
      first = false;
      return Promise.reject(finErrorRaw("INGEST_NOT_FOUND", "not held", {}));
    };
    const resume: typeof ingestResume = () => Promise.reject(finErrorRaw("INGEST_OFFSET", "the staged file is short", {}));
    const r = await rig({ write, resume });
    const s = await r.begin(DEV_A, media(2 * MIB));
    // The writer fails before a byte of the body is read: the answer comes with none sent.
    const h = r.hold(s, 0, MIB);
    // Not a 409 the client would loop on: the session fails.
    expect(await h.result).toEqual({ status: 500 });
    expect(r.store.get(s.session)?.state).toBe("failed");
  });

  test("progress_not_recorded_fails_session", async () => {
    const r = await rig({ sessions: (api) => ({ check: (t, id) => api.check(t, id), end: api.end.bind(api), reopen: (row) => api.reopen(row), discardEnded: (id) => api.discardEnded(id), chunkWritten: () => { throw new Error("disk I/O error"); } }) });
    const s = await r.begin(DEV_A, media(2 * MIB));
    const got = await r.put(s, 0, MIB);
    // fin-node took the chunk but the row did not move: the two disagree, the session fails.
    expect(got.status).toBe(500);
    expect(r.store.get(s.session)?.state).toBe("failed");
    await until(() => !existsSync(dirname(r.staged(s))));
  });

  test("expect_continue_bad_put_refused_before_body", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    const bad = await r.raw();
    bad.write(`PUT /ingest/${s.session} HTTP/1.1\r\nHost: 127.0.0.1:${r.port()}\r\nIngest-Token: ${s.token}\r\nIngest-Offset: ${MIB}\r\nIngest-Chunk-Hash: ${hashOf(s.bytes.subarray(0, MIB))}\r\nContent-Type: application/octet-stream\r\nContent-Length: ${MIB}\r\nExpect: 100-continue\r\n\r\n`);
    const text = await readAll(bad);
    expect(text).toMatch(/^HTTP\/1\.1 409 /);
    expect(text).not.toContain("100 Continue");
    expect(text).toContain("INGEST_OFFSET");
    // A good one is told to go on, and its body is taken.
    const good = await r.raw();
    good.write(`PUT /ingest/${s.session} HTTP/1.1\r\nHost: 127.0.0.1:${r.port()}\r\nIngest-Token: ${s.token}\r\nIngest-Offset: 0\r\nIngest-Chunk-Hash: ${hashOf(s.bytes.subarray(0, MIB))}\r\nContent-Type: application/octet-stream\r\nContent-Length: ${MIB}\r\nExpect: 100-continue\r\nConnection: close\r\n\r\n`);
    const [c] = (await once(good, "data")) as [Buffer];
    expect(c.toString("latin1")).toMatch(/^HTTP\/1\.1 100 Continue/);
    good.write(s.bytes.subarray(0, MIB));
    expect(await readAll(good)).toMatch(/HTTP\/1\.1 204 /);
    expect(r.store.get(s.session)?.offset).toBe(MIB);
  });

  test("put_after_done_404", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(MIB));
    expect((await r.put(s, 0, MIB)).status).toBe(202);
    const result = { location: { root: { kind: "project" as const }, path: "sources/clip.mp4" }, path: "/p/sources/clip.mp4", fingerprint: `fp2:${"0".repeat(64)}`, contentHash: hashOf(s.bytes), bytes: MIB, displayName: "clip.mp4" };
    expect(await r.api.end(s.session, "done", { result })).toBe(true);
    expect((await r.head(s)).status).toBe(404);
    expect((await r.put(s, 0, MIB)).status).toBe(404);
  });

  test("token_missing_or_in_url_404", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    expect((await r.call("HEAD", `/ingest/${s.session}`, {})).status).toBe(404);
    expect((await r.call("HEAD", `/ingest/${s.session}?token=${s.token}`, {})).status).toBe(404);
    expect((await r.call("HEAD", `/ingest/${s.session}/${s.token}`, {})).status).toBe(404);
    expect((await r.call("HEAD", `/ingest/${s.token}`, {})).status).toBe(404);
  });

  test("cors_allows_ingest_token_header", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    const pre = await r.call("OPTIONS", `/ingest/${s.session}`, { origin: ORIGIN, "access-control-request-method": "PUT", "access-control-request-headers": "ingest-token, ingest-offset, ingest-chunk-hash, content-type" });
    expect(pre.status).toBe(204);
    expect(pre.headers["access-control-allow-origin"]).toBe(ORIGIN);
    expect(String(pre.headers["access-control-allow-headers"]).toLowerCase().split(/,\s*/)).toEqual(expect.arrayContaining(["ingest-token", "ingest-offset", "ingest-chunk-hash", "content-type"]));
    expect(String(pre.headers["access-control-allow-methods"])).toMatch(/PUT/);
    expect(pre.headers["access-control-allow-credentials"]).toBeUndefined();
    const got = await r.put(s, 0, MIB, undefined, { origin: ORIGIN });
    expect(got.status).toBe(204);
    expect(got.headers["access-control-allow-origin"]).toBe(ORIGIN);
    expect(String(got.headers["access-control-expose-headers"]).toLowerCase()).toMatch(/ingest-offset.*ingest-state|ingest-state.*ingest-offset/);
    expect(got.headers["access-control-allow-credentials"]).toBeUndefined();
    // No preflight answer without an origin.
    expect((await r.call("OPTIONS", `/ingest/${s.session}`, {})).status).toBe(404);
  });

  test("closed_project_put_paused", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    r.open.delete(PROJECT);
    const got = await r.put(s, 0, MIB);
    expect(got.status).toBe(409);
    expect(errorOf(got)).toMatchObject({ code: "INGEST_PAUSED", details: { projectId: PROJECT } });
    r.open.add(PROJECT);
    expect((await r.put(s, 0, MIB)).status).toBe(204);
  });

  test("streamed_body_not_buffered", { timeout: 120_000 }, async () => {
    const r = await rig({ chunkBytes: 64 * MIB });
    const s = await r.begin(DEV_A, media(64 * MIB));
    const h = r.hold(s, 0, 64 * MIB);
    const use = () => process.memoryUsage().heapUsed + process.memoryUsage().arrayBuffers;
    const base = use();
    let peak = base;
    for (let at = 0; at < s.bytes.length; at += MIB) {
      if (!h.req.write(s.bytes.subarray(at, at + MIB))) await once(h.req, "drain");
      peak = Math.max(peak, use());
    }
    h.req.end();
    expect(await h.result).toEqual({ status: 202 });
    expect(peak - base).toBeLessThan(16 * MIB);
  });

  test("bad_host_403", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    const got = await r.call("HEAD", `/ingest/${s.session}`, { host: "evil.example:80", "ingest-token": s.token });
    expect(got.status).toBe(403);
    const put = await r.put(s, 0, MIB, undefined, { host: "evil.example:80" });
    expect([put.status, errorOf(put).code]).toEqual([403, "HOST_REFUSED"]);
  });

  test("bad_origin_403_no_cors", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    const got = await r.put(s, 0, MIB, undefined, { origin: "https://evil.example" });
    expect([got.status, errorOf(got).code]).toEqual([403, "ORIGIN_REFUSED"]);
    expect(got.headers["access-control-allow-origin"]).toBeUndefined();
    const pre = await r.call("OPTIONS", `/ingest/${s.session}`, { origin: "https://evil.example", "access-control-request-method": "PUT" });
    expect([pre.status, pre.headers["access-control-allow-origin"]]).toEqual([403, undefined]);
  });

  test("unknown_expired_revoked_other_session_tokens_identical_404", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    const other = await r.begin(DEV_B, media(2 * MIB));
    const expired = await r.begin(DEV_A, media(2 * MIB));
    await r.api.end(expired.session, "expired");
    const revoked = await r.begin(DEV_B, media(3 * MIB));
    r.live.delete(DEV_B.id);
    const tokens = { unknown: randomBytes(32).toString("base64url"), malformed: "not a token", otherSession: other.token, expired: expired.token, revoked: revoked.token };
    const shape = (g: Got) => ({ status: g.status, body: g.body.toString("utf8"), type: g.headers["content-type"], length: g.headers["content-length"], cache: g.headers["cache-control"] });
    const heads = await Promise.all(Object.values(tokens).map((t) => r.call("HEAD", `/ingest/${s.session}`, { "ingest-token": t })));
    const puts = await Promise.all(Object.values(tokens).map((t) => r.put(s, 0, MIB, undefined, { "ingest-token": t })));
    for (const g of heads) expect(shape(g)).toEqual(shape(heads[0]!));
    for (const g of puts) expect(shape(g)).toEqual(shape(puts[0]!));
    expect(shape(puts[0]!)).toMatchObject({ status: 404 });
    expect(errorOf(puts[0]!)).toMatchObject({ code: "INGEST_NOT_FOUND", details: { session: s.session } });
    expect(r.store.get(s.session)?.offset).toBe(0);
  });

  test("extra_segment_or_query_404", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    for (const path of [`/ingest/${s.session}/x`, `/ingest/${s.session}?t=1`, `/ingest/%2e%2e`, `/ingest/..%2f${s.session}`, `/ingest//${s.session}`, "/ingest/", "/ingest", `/ingest/${s.session.toUpperCase()}`]) {
      const got = await r.call("HEAD", path, { "ingest-token": s.token });
      expect(got.status, path).toBe(404);
    }
    expect(isIngestRequest(`/ingest/${s.session}`)).toBe(true);
    expect(isIngestRequest("/ingestx")).toBe(false);
  });

  test("wrong_offset_409_with_current", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(3 * MIB));
    expect((await r.put(s, 0, MIB)).status).toBe(204);
    // A replay of the chunk already written changes nothing: the client learns where to go on.
    const replay = await r.put(s, 0, MIB);
    expect([replay.status, replay.headers["ingest-offset"], errorOf(replay)]).toEqual([409, String(MIB), expect.objectContaining({ code: "INGEST_OFFSET", details: { expected: MIB } })]);
    const ahead = await r.put(s, 2 * MIB, MIB);
    expect([ahead.status, ahead.headers["ingest-offset"]]).toEqual([409, String(MIB)]);
    expect(readFileSync(r.staged(s)).equals(s.bytes.subarray(0, MIB))).toBe(true);
  });

  test("declared_length_over_cap_refused_unread", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(4 * MIB));
    const sock = await r.raw();
    sock.write(`PUT /ingest/${s.session} HTTP/1.1\r\nHost: 127.0.0.1:${r.port()}\r\nIngest-Token: ${s.token}\r\nIngest-Offset: 0\r\nIngest-Chunk-Hash: ${hashOf(s.bytes.subarray(0, MIB))}\r\nContent-Type: application/octet-stream\r\nContent-Length: ${MIB + 1}\r\n\r\n`);
    const text = await readAll(sock);
    expect(text).toMatch(/^HTTP\/1\.1 413 /);
    expect(r.store.get(s.session)?.offset).toBe(0);
  });

  test("length_past_bytes_refused", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(MIB + MIB / 2));
    expect((await r.put(s, 0, MIB)).status).toBe(204);
    const past = await r.put(s, MIB, MIB, undefined, { "ingest-chunk-hash": hashOf(Buffer.concat([s.bytes.subarray(MIB), Buffer.alloc(MIB / 2)])) });
    expect(past.status).toBe(413);
    // A chunk shorter than the session's size, but the last, is refused too: chunks are `chunkBytes`.
    const short = await r.put(s, MIB, 1000);
    expect([short.status, errorOf(short).details]).toEqual([400, { reason: "chunkLength", expected: MIB / 2 }]);
    expect((await r.put(s, MIB, 0, undefined, { "content-length": "0" })).status).toBe(400);
    expect((await r.put(s, MIB, MIB / 2)).status).toBe(202);
  });

  test("body_shorter_than_declared_discarded", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    const sock = await r.raw();
    sock.write(`PUT /ingest/${s.session} HTTP/1.1\r\nHost: 127.0.0.1:${r.port()}\r\nIngest-Token: ${s.token}\r\nIngest-Offset: 0\r\nIngest-Chunk-Hash: ${hashOf(s.bytes.subarray(0, MIB))}\r\nContent-Type: application/octet-stream\r\nContent-Length: ${MIB}\r\n\r\n`);
    sock.write(s.bytes.subarray(0, 200_000));
    await until(() => (r.watches.get(s.session)?.received ?? 0) >= 200_000);
    sock.end();
    await readAll(sock);
    await until(() => !r.flights.busy(s.session));
    expect(statSync(r.staged(s)).size).toBe(0);
    expect(r.store.get(s.session)?.offset).toBe(0);
    expect((await r.put(s, 0, MIB)).status).toBe(204);
  });

  test("chunk_hash_mismatch_422_offset_unchanged", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    const agent = r.agent();
    const bad = await r.put(s, 0, MIB, agent, { "ingest-chunk-hash": hashOf(s.bytes.subarray(1, MIB + 1)) });
    expect([bad.status, errorOf(bad)]).toEqual([422, expect.objectContaining({ code: "INGEST_CHUNK_HASH", details: { offset: 0 } })]);
    expect(statSync(r.staged(s)).size).toBe(0);
    // The body was read whole, so the connection stays for the resend.
    const again = await r.put(s, 0, MIB, agent);
    expect([again.status, again.reused]).toEqual([204, true]);
    // A malformed hash is refused before the body.
    expect((await r.put(s, MIB, MIB, undefined, { "ingest-chunk-hash": "blake3:XYZ" })).status).toBe(400);
  });

  test("non_octet_stream_415", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    for (const type of ["text/plain", "application/json", ""]) {
      const got = await r.put(s, 0, MIB, undefined, { "content-type": type });
      expect(got.status, type).toBe(415);
    }
    expect(r.store.get(s.session)?.offset).toBe(0);
  });

  test("first_chunk_unsupported_type_fails_session", async () => {
    const r = await rig();
    const elf = Buffer.concat([Buffer.from([0x7f, 0x45, 0x4c, 0x46, 2, 1, 1, 0]), randomBytes(2 * MIB - 8)]);
    const s = await r.begin(DEV_A, elf);
    const got = await r.put(s, 0, MIB);
    expect([got.status, errorOf(got).code]).toEqual([415, "ASSET_TYPE_UNSUPPORTED"]);
    expect(r.store.get(s.session)).toMatchObject({ state: "failed", error: { code: "ASSET_TYPE_UNSUPPORTED" } });
    await until(() => !r.flights.busy(s.session));
    expect((await r.head(s)).status).toBe(404);
  });

  test("slow_body_cut_and_discarded", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    expect((await r.put(s, 0, MIB)).status).toBe(204);
    r.watches.delete(s.session);
    const h = r.hold(s, MIB, MIB);
    h.req.write(s.bytes.subarray(MIB, MIB + 300_000));
    await until(() => (r.watches.get(s.session)?.received ?? 0) >= 300_000);
    r.advance(INGEST_STALL_MS);
    expect(await h.result).toBeInstanceOf(Error);
    await until(() => !r.flights.busy(s.session));
    expect(statSync(r.staged(s)).size).toBe(MIB);
    expect(r.store.get(s.session)?.offset).toBe(MIB);
    expect((await r.put(s, MIB, MIB)).status).toBe(202);
  });

  test("second_concurrent_put_busy", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    const h = r.hold(s, 0, MIB);
    await until(() => r.flights.busy(s.session));
    const second = await r.put(s, 0, MIB);
    expect([second.status, errorOf(second)]).toEqual([409, expect.objectContaining({ code: "INGEST_BUSY", details: { session: s.session } })]);
    h.req.end(s.bytes.subarray(0, MIB));
    expect(await h.result).toEqual({ status: 204 });
  });

  test("fifth_device_stream_503", async () => {
    const r = await rig();
    const ss = await Promise.all(Array.from({ length: MAX_INGEST_PER_DEVICE + 1 }, () => r.begin(DEV_A, media(2 * MIB))));
    const held = ss.slice(0, MAX_INGEST_PER_DEVICE).map((s) => r.hold(s, 0, MIB));
    await until(() => ss.slice(0, MAX_INGEST_PER_DEVICE).every((s) => r.flights.busy(s.session)));
    const fifth = await r.put(ss[MAX_INGEST_PER_DEVICE]!, 0, MIB);
    expect([fifth.status, fifth.headers["retry-after"]]).toEqual([503, "5"]);
    // Another device still gets through.
    const b = await r.begin(DEV_B, media(2 * MIB));
    expect((await r.put(b, 0, MIB)).status).toBe(204);
    held.forEach((h, i) => h.req.end(ss[i]!.bytes.subarray(0, MIB)));
    expect(await Promise.all(held.map((h) => h.result))).toEqual(held.map(() => ({ status: 204 })));
  });

  test("listener_stream_cap_503", async () => {
    expect(MAX_INGEST_STREAMS).toBe(16);
    const r = await rig({ maxStreams: 2 });
    const [a, b, c] = [await r.begin(DEV_A, media(2 * MIB)), await r.begin(DEV_B, media(2 * MIB)), await r.begin(DEV_A, media(2 * MIB))];
    const held = [r.hold(a, 0, MIB), r.hold(b, 0, MIB)];
    await until(() => r.flights.busy(a.session) && r.flights.busy(b.session));
    const third = await r.put(c, 0, MIB);
    expect([third.status, third.headers["retry-after"]]).toEqual([503, "5"]);
    held[0]!.req.end(a.bytes.subarray(0, MIB));
    held[1]!.req.end(b.bytes.subarray(0, MIB));
    await Promise.all(held.map((h) => h.result));
    expect((await r.put(c, 0, MIB)).status).toBe(204);
  });

  test("responses_and_logs_never_carry_token", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    await r.head(s);
    await r.put(s, 0, MIB, undefined, { "ingest-chunk-hash": hashOf(Buffer.alloc(MIB)) });
    await r.put(s, MIB, MIB);
    await r.put(s, 0, MIB);
    await r.put(s, 0, MIB, undefined, { "content-type": "text/plain" });
    const elf = await r.begin(DEV_A, Buffer.concat([Buffer.from([0x7f, 0x45, 0x4c, 0x46]), randomBytes(MIB - 4)]));
    await r.put(elf, 0, MIB);
    expect(r.answers.length).toBeGreaterThanOrEqual(6);
    for (const g of r.answers) {
      for (const t of [s.token, elf.token]) {
        expect(JSON.stringify(g.headers)).not.toContain(t);
        expect(g.body.toString("latin1")).not.toContain(t);
      }
    }
    for (const line of r.logs) for (const t of [s.token, elf.token]) expect(line).not.toContain(t);
  });

  test("remote_listener_over_tls", async () => {
    const r = await rig({ tls: true });
    const s = await r.begin(DEV_A, media(2 * MIB));
    const agent = r.agent();
    expect((await r.head(s, agent)).headers["ingest-offset"]).toBe("0");
    const answers = await upload(r, s, MIB, agent);
    expect(answers.map((a) => [a.status, a.reused])).toEqual([
      [204, true],
      [202, true],
    ]);
    expect((await r.put(s, 0, MIB, undefined, { host: "evil.example:443" })).status).toBe(403);
  });
});

describe("the body's clock (BodyWatch)", () => {
  const T0 = 1_000_000;
  test("a steady 100 KiB/s is never cut", () => {
    const w = new BodyWatch(T0);
    for (let s = 1; s <= 600; s++) {
      w.got(100 * 1024, T0 + s * 1000);
      expect(w.check(T0 + s * 1000), String(s)).toBeUndefined();
    }
  });

  test("no byte for INGEST_STALL_MS is a stall", () => {
    const w = new BodyWatch(T0);
    w.got(10, T0 + 1000);
    expect(w.check(T0 + INGEST_STALL_MS)).toBeUndefined();
    expect(w.check(T0 + 1000 + INGEST_STALL_MS)).toBe("stall");
  });

  test("under INGEST_MIN_RATE over a window after the first is slow", () => {
    const w = new BodyWatch(T0);
    // A fast start, then a trickle just under the rate: cut once a whole window of it is seen.
    w.got(10 * INGEST_MIN_RATE, T0 + 1000);
    let cut: string | undefined;
    let at = T0 + 1000;
    for (let s = 2; s <= 120 && cut === undefined; s++) {
      at = T0 + s * 1000;
      w.got(INGEST_MIN_RATE - 1024, at);
      cut = w.check(at);
    }
    expect(cut).toBe("slow");
    expect(at - T0).toBeGreaterThanOrEqual(60_000);
    expect(at - T0).toBeLessThanOrEqual(62_000);
  });

  test("the first window is free", () => {
    const w = new BodyWatch(T0);
    for (let s = 1; s < 60; s++) {
      w.got(1024, T0 + s * 1000);
      expect(w.check(T0 + s * 1000), String(s)).toBeUndefined();
    }
    expect(w.received).toBe(59 * 1024);
  });
});

describe("the lifecycle over the route (Task 8)", () => {
  test("revoke_ends_sessions_and_cuts_inflight_put (rows ended and the socket cut before revokeDevice returns)", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(2 * MIB));
    const h = r.hold(s, 0, MIB);
    h.req.write(s.bytes.subarray(0, 64 * 1024));
    await until(() => (r.watches.get(s.session)?.received ?? 0) >= 64 * 1024);
    const sweeper = new IngestSweeper({
      api: r.api,
      store: r.store,
      stagingDir: dirname(dirname(r.staged(s))),
      settings: () => INGEST_DEFAULTS,
      now: () => r.clock.now,
      flights: r.flights,
      projectKnown: () => true,
      projectFolder: async () => undefined,
      native: { discard: ingestDiscard, sweepTemps: async () => [] },
    });
    const cut: Array<[string, boolean]> = [];
    const realCut = r.flights.cut.bind(r.flights);
    r.flights.cut = (id: string) => {
      const done = realCut(id);
      cut.push([id, done]);
      return done;
    };
    revokeDevice(
      {
        tickets: { dropWhere: () => 0 },
        connections: { closeWhere: () => 0, revoke: () => undefined },
        audit: { append: () => undefined } as unknown as Audit,
        devices: { get: () => ({ name: "phone" }), markEnded: (id: string) => r.live.delete(id), persist: () => undefined },
        ingest: { endDevice: (id: string) => sweeper.revoke(id) },
      },
      DEV_A.id,
      { reason: "owner", by: { kind: "console", id: "c" } },
    );
    // Before `revokeDevice` returned: the row ended and the request in flight cut.
    expect(r.store.get(s.session)?.state).toBe("failed");
    expect(cut).toEqual([[s.session, true]]);
    expect(await h.result).toBeInstanceOf(Error);
    // The partial chunk never advanced the row; the staging goes once the request is over.
    await until(() => !existsSync(dirname(r.staged(s))));
    expect(r.store.get(s.session)?.offset).toBe(0);
  });

  test("closed_project_pauses_sessions and reopened_project_resumes", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(3 * MIB));
    expect((await r.put(s, 0, MIB)).status).toBe(204);
    r.open.delete(PROJECT);
    const paused = await r.put(s, MIB, MIB);
    expect([paused.status, errorOf(paused).code]).toEqual([409, "INGEST_PAUSED"]);
    // Paused, not ended: the session, its offset and its token stay.
    expect(r.store.get(s.session)).toMatchObject({ state: "open", offset: MIB });
    r.open.add(PROJECT);
    expect((await r.put(s, MIB, MIB)).status).toBe(204);
    expect((await r.put(s, 2 * MIB, MIB)).status).toBe(202);
  });
});


describe("expiry over the route (Task 8)", () => {
  test("a paused session expires, and its PUT then 404s (abandoned_session_cannot_be_written_after_expiry)", async () => {
    const r = await rig();
    const s = await r.begin(DEV_A, media(3 * MIB));
    expect((await r.put(s, 0, MIB)).status).toBe(204);
    r.open.delete(PROJECT);
    expect((await r.put(s, MIB, MIB)).status).toBe(409);
    // Closing pauses; the idle clock runs on.
    r.clock.now += 48 * 3_600_000 + 1;
    const sweeper = new IngestSweeper({
      api: r.api,
      store: r.store,
      stagingDir: dirname(dirname(r.staged(s))),
      settings: () => INGEST_DEFAULTS,
      now: () => r.clock.now,
      flights: r.flights,
      projectKnown: () => true,
      projectFolder: async () => undefined,
      native: { discard: ingestDiscard, sweepTemps: async () => [] },
    });
    await sweeper.sweep();
    expect(r.store.get(s.session)?.state).toBe("expired");
    r.open.add(PROJECT);
    const after = await r.put(s, MIB, MIB);
    expect([after.status, errorOf(after).code]).toEqual([404, "INGEST_NOT_FOUND"]);
    expect(existsSync(dirname(r.staged(s)))).toBe(false);
  });
});
