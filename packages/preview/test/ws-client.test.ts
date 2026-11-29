// The browser's RPC client (#317, arch D49) against a scripted `/rpc` server
// (`support/ws-server.ts`). The client runs on Node's own `WebSocket` (the WHATWG API a page
// has); the refused upgrade's failure is a double that only errors and closes, as a browser
// reports it (no status, no body).
import { afterEach, describe, expect, it } from "vitest";
import { isFinError } from "../src/session/rpc.ts";
import { connect, type WireClient } from "../src/rpc/ws-client.ts";
import { type Conn, type Frame, type ScriptedServer, startWsServer, WsClient } from "./support/ws-server.ts";

const GEN = { incarnation: "inc-1", n: 0 };
const SUB = { projectId: "p1", branch: "main", fromRev: 3, generation: GEN };
const servers: ScriptedServer[] = [];
const clients: WireClient[] = [];

afterEach(async () => {
  for (const c of clients.splice(0)) c.close();
  for (const s of servers.splice(0)) await s.stop();
});

async function server(opts: Parameters<typeof startWsServer>[0] = {}): Promise<ScriptedServer> {
  const s = await startWsServer(opts);
  servers.push(s);
  return s;
}

function client(opts: Parameters<typeof connect>[0]): WireClient {
  const c = connect(opts);
  clients.push(c);
  return c;
}

/** Tickets `t1`, `t2`, …, and how many were asked for. */
function tickets(): { next: () => Promise<string>; count: () => number } {
  let n = 0;
  return { next: async () => `t${++n}`, count: () => n };
}

const requests = (frames: Frame[]): Frame[] => frames.filter((f) => f._tag === "Request");
const acks = (frames: Frame[]): number => frames.filter((f) => f._tag === "Ack").length;
const tick = (ms = 30): Promise<void> => new Promise((r) => setTimeout(r, ms));

/** A WebSocket the server refused, as a page sees it: an `error`, then an abnormal `close`. */
class RefusedSocket extends EventTarget {
  static offered: string[][] = [];
  readonly readyState: number = 3;
  readonly protocol = "";
  binaryType = "blob";
  constructor(_url: string, protocols: string[]) {
    super();
    RefusedSocket.offered.push(protocols);
    setTimeout(() => {
      this.dispatchEvent(new Event("error"));
      this.dispatchEvent(Object.assign(new Event("close"), { code: 1006, reason: "", wasClean: false }));
    }, 5);
  }
  send(): void {
    throw new Error("not open");
  }
  close(): void {}
}

describe("ws-client", () => {
  it("offers_each_protocol_version", async () => {
    const s = await server({ range: { min: 2, max: 4 }, onRequest: (conn, req) => conn.succeed(req.id, { protocolVersion: 3 }) });
    const t = tickets();
    const c = client({ url: s.url, ticket: t.next, protocol: { min: 2, max: 3 } });
    await c.serverHello({});
    const conn = await s.conn();
    expect(conn.offered).toEqual(["finisher.v2", "finisher.v3", "finisher.ticket.t1"]);
    // The hello states the client's range unless the caller gives one (arch D39).
    expect(requests(conn.received)[0]).toEqual({ _tag: "Request", id: "1", tag: "server.hello", payload: { protocol: { min: 2, max: 3 } }, headers: [] });
    expect(c.stats().protocol).toBe("finisher.v3");
    // The default range is the contracts' (`PROTOCOL_MIN..PROTOCOL_VERSION`).
    const d = client({ url: s.url, ticket: t.next });
    await d.serverHello({});
    expect((await s.conn(1)).offered).toEqual(["finisher.v2", "finisher.ticket.t2"]);
  });

  it("refused_upgrade_answers_426_with_range", async () => {
    // What the test server answers a refused upgrade, read from the runner's side (`ws` reads
    // what a page cannot): the status and body are `finisherd`'s own `versionRefusal`
    // (`protocol-range.ts`, which `upgrade.ts`'s check returns); the HTTP head is the helper's
    // copy of `upgrade.ts`'s `refuse`. finisherd's own 426 is tested in `apps/finisherd`.
    const s = await server({ range: { min: 3, max: 4 } });
    const sock = new WsClient(s.url, ["finisher.v2", "finisher.ticket.t1"]);
    const res = await new Promise<{ status: number; body: string }>((resolve, reject) => {
      sock.once("unexpected-response", (_req, r) => {
        let body = "";
        r.on("data", (d: Buffer) => (body += String(d)));
        r.on("end", () => resolve({ status: r.statusCode ?? 0, body }));
      });
      sock.once("open", () => reject(new Error("upgraded")));
    });
    expect(res.status).toBe(426);
    expect(JSON.parse(res.body)).toEqual({ protocol: { min: 3, max: 4 } });
    // And the plain `GET /rpc` the client asks after a failed open answers the same.
    const plain = await fetch(`http://127.0.0.1:${s.port}/rpc`);
    expect(plain.status).toBe(426);
    expect(await plain.json()).toEqual({ protocol: { min: 3, max: 4 } });
  });

  it("failed_open_then_http_range_is_mismatch", async () => {
    const s = await server({ range: { min: 5, max: 6 } });
    RefusedSocket.offered = [];
    const c = client({ url: s.url, ticket: tickets().next, WebSocket: RefusedSocket });
    const err = await c.projectList({}).then(
      () => undefined,
      (e: unknown) => e,
    );
    expect(isFinError(err)).toBe(true);
    expect(err).toMatchObject({ code: "PROTOCOL_MISMATCH", details: { serverRange: { min: 5, max: 6 }, clientRange: { min: 2, max: 2 } } });
    expect(RefusedSocket.offered).toEqual([["finisher.v2", "finisher.ticket.t1"]]);
  });

  it("failed_open_with_overlapping_range_is_transport_error", async () => {
    // The ranges meet, so the refusal was something else (a ticket, an origin): not a mismatch.
    const s = await server({ range: { min: 2, max: 3 } });
    const c = client({ url: s.url, ticket: tickets().next, WebSocket: RefusedSocket });
    const err = await c.projectList({}).then(
      () => undefined,
      (e: unknown) => e,
    );
    expect(err).toBeInstanceOf(Error);
    expect(isFinError(err)).toBe(false);
    // No answer at all (nothing listens) is a transport failure too.
    await s.stop();
    servers.length = 0;
    const gone = client({ url: s.url, ticket: tickets().next, WebSocket: RefusedSocket });
    const err2 = await gone.projectList({}).then(
      () => undefined,
      (e: unknown) => e,
    );
    expect(err2).toBeInstanceOf(Error);
    expect(isFinError(err2)).toBe(false);
  });

  it("methods_send_their_tags", async () => {
    const s = await server({ onRequest: (conn, req) => conn.succeed(req.id, { echo: req.tag }) });
    const c = client({ url: s.url, ticket: tickets().next });
    const tx = { txId: "x", author: "a", branch: "main", baseRev: 3, schemaVersion: 8, ops: [] };
    const calls: Array<[string, () => Promise<unknown>, unknown]> = [
      ["project.list", () => c.projectList({}), {}],
      ["project.open", () => c.projectOpen({ projectId: "p1" }), { projectId: "p1" }],
      ["project.create", () => c.projectCreate({ name: "N", rate: "30" }), { name: "N", rate: "30" }],
      ["snapshot.get", () => c.snapshotGet({ projectId: "p1", branch: "main" }), { projectId: "p1", branch: "main" }],
      ["tx.commit", () => c.txCommit({ projectId: "p1", tx, generation: GEN }), { projectId: "p1", tx, generation: GEN }],
      ["media.url", () => c.mediaUrl({ projectId: "p1", asset: "a1", rung: "proxy540" } as never), { projectId: "p1", asset: "a1", rung: "proxy540" }],
      ["media.previewFrames", () => c.mediaPreviewFrames({ projectId: "p1", timeline: "tl", at: ["0"] }), { projectId: "p1", timeline: "tl", at: ["0"] }],
      ["media.proxy", () => c.mediaProxy({ projectId: "p1", asset: "a1", tier: "1080", codec: "av1", wait: false }), { projectId: "p1", asset: "a1", tier: "1080", codec: "av1", wait: false }],
      ["media.pcm", () => c.mediaPcm({ projectId: "p1", asset: "a2", branch: "main", wait: false }), { projectId: "p1", asset: "a2", branch: "main", wait: false }],
      ["media.templateVerdict", () => c.mediaTemplateVerdict({ projectId: "p1", asset: "lt1", side: 2048 }), { projectId: "p1", asset: "lt1", side: 2048 }],
      ["media.svgVerdict", () => c.mediaSvgVerdict({ projectId: "p1", asset: "s1", branch: "main" }), { projectId: "p1", asset: "s1", branch: "main" }],
    ];
    for (const [tag, call] of calls) expect(await call()).toEqual({ echo: tag });
    const sent = requests((await s.conn()).received);
    expect(sent.map((f) => [f.tag, f.payload])).toEqual(calls.map(([tag, , payload]) => [tag, payload]));
    expect(sent.map((f) => f.id)).toEqual(["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11"]);
  });

  it("jobs_watch_streams_job_events", async () => {
    const s = await server();
    const c = client({ url: s.url, ticket: tickets().next });
    const got: unknown[] = [];
    const run = (async () => {
      for await (const e of c.jobsWatch({ ids: ["j1"] }, new AbortController().signal)) got.push(e);
    })();
    const conn = await s.conn();
    const [req] = requests(await conn.until((f) => requests(f).length === 1));
    expect(req).toMatchObject({ tag: "jobs.watch", payload: { ids: ["j1"] } });
    conn.chunk(req!.id, [{ type: "state", jobView: { id: "j1", state: "running" } }]);
    await conn.until((f) => acks(f) === 1);
    conn.chunk(req!.id, [{ type: "state", jobView: { id: "j1", state: "succeeded" } }]);
    await conn.until((f) => acks(f) === 2);
    conn.succeed(req!.id, null);
    await run;
    expect(got).toEqual([
      { type: "state", jobView: { id: "j1", state: "running" } },
      { type: "state", jobView: { id: "j1", state: "succeeded" } },
    ]);
  });

  it("presence_update_and_subscribe_send_their_tags", async () => {
    const s = await server({ onRequest: (conn, req) => (req.tag === "presence.update" ? conn.succeed(req.id, { accepted: true }) : undefined) });
    const c = client({ url: s.url, ticket: tickets().next });
    const update = { projectId: "p1", branch: "main", state: { timeline: "tl", playhead: { time: "1" } } };
    expect(await c.presenceUpdate(update)).toEqual({ accepted: true });
    const got: unknown[] = [];
    const run = (async () => {
      for await (const item of c.presenceSubscribe({ projectId: "p1" }, new AbortController().signal)) got.push(item);
    })();
    const conn = await s.conn();
    const reqs = requests(await conn.until((f) => requests(f).length === 2));
    expect(reqs.map((r) => [r.tag, r.payload])).toEqual([
      ["presence.update", update],
      ["presence.subscribe", { projectId: "p1" }],
    ]);
    const item = { type: "left", sender: { kind: "device", id: "d1" }, connection: "c1" };
    conn.chunk(reqs[1]!.id, [item]);
    await conn.until((f) => acks(f) === 1);
    conn.succeed(reqs[1]!.id, null);
    await run;
    expect(got).toEqual([item]);
  });

  it("unary_error_exit_throws_fin_error", async () => {
    const s = await server({ onRequest: (conn, req) => conn.fail(req.id, { code: "CONFLICT", message: "moved", details: { reason: "headMoved" } }) });
    const c = client({ url: s.url, ticket: tickets().next });
    const err = await c.txCommit({ projectId: "p1", tx: {}, generation: GEN }).then(
      () => undefined,
      (e: unknown) => e,
    );
    expect(err).toEqual({ code: "CONFLICT", message: "moved", details: { reason: "headMoved" } });
  });

  it("stream_acks_after_consumer", async () => {
    const s = await server();
    const c = client({ url: s.url, ticket: tickets().next });
    const it = c.opsSubscribe(SUB, new AbortController().signal)[Symbol.asyncIterator]();
    const first = it.next();
    const conn = await s.conn();
    const [req] = requests(await conn.until((f) => requests(f).length === 1));
    expect(req).toMatchObject({ tag: "ops.subscribe", payload: SUB });
    conn.chunk(req!.id, [{ rev: 4 }, { rev: 5 }]);
    expect((await first).value).toEqual({ rev: 4 });
    expect((await it.next()).value).toEqual({ rev: 5 });
    await tick();
    // The consumer holds the last value: nothing is acknowledged until it asks for more.
    expect(acks(conn.received)).toBe(0);
    const third = it.next();
    await conn.until((f) => acks(f) === 1);
    expect(conn.received.at(-1)).toEqual({ _tag: "Ack", requestId: req!.id });
    conn.chunk(req!.id, [{ rev: 6 }]);
    expect((await third).value).toEqual({ rev: 6 });
    const fourth = it.next();
    await conn.until((f) => acks(f) === 2);
    conn.succeed(req!.id, null);
    expect(await fourth).toEqual({ done: true, value: undefined });
    expect(conn.received.filter((f) => f._tag === "Interrupt")).toEqual([]);
  });

  it("patches_stream_and_unknown_frames", async () => {
    const s = await server();
    const c = client({ url: s.url, ticket: tickets().next });
    const got: unknown[] = [];
    const done = (async () => {
      for await (const p of c.patchesSubscribe(SUB, new AbortController().signal)) got.push(p);
    })();
    const conn = await s.conn();
    const [req] = requests(await conn.until((f) => requests(f).length === 1));
    expect(req!.tag).toBe("patches.subscribe");
    conn.sendRaw(`${JSON.stringify({ _tag: "Hint", requestId: req!.id })}\n${JSON.stringify({ _tag: "Chunk", requestId: req!.id, values: [{ rev: 4, txId: "t" }], extra: 1 })}\n`);
    await conn.until((f) => acks(f) === 1);
    conn.succeed(req!.id, null);
    await done;
    expect(got).toEqual([{ rev: 4, txId: "t" }]);
    expect(c.stats().skipped).toBe(1);
  });

  it("stream_error_exit_throws_fin_error", async () => {
    const s = await server();
    const c = client({ url: s.url, ticket: tickets().next });
    const got: unknown[] = [];
    const run = (async () => {
      for await (const tx of c.opsSubscribe(SUB, new AbortController().signal)) got.push(tx);
    })();
    const conn = await s.conn();
    const [req] = requests(await conn.until((f) => requests(f).length === 1));
    conn.chunk(req!.id, [{ rev: 4 }]);
    await conn.until((f) => acks(f) === 1);
    conn.fail(req!.id, { code: "HISTORY_REWOUND", message: "rewound", details: { branch: "main" }, fix: "read again" });
    await expect(run).rejects.toEqual({ code: "HISTORY_REWOUND", message: "rewound", details: { branch: "main" }, fix: "read again" });
    expect(got).toEqual([{ rev: 4 }]);
  });

  it("abort_ends_stream", async () => {
    const s = await server();
    const c = client({ url: s.url, ticket: tickets().next });
    const ac = new AbortController();
    const it = c.opsSubscribe(SUB, ac.signal)[Symbol.asyncIterator]();
    const pending = it.next();
    const conn = await s.conn();
    const [req] = requests(await conn.until((f) => requests(f).length === 1));
    ac.abort();
    expect(await pending).toEqual({ done: true, value: undefined });
    await conn.until((f) => f.some((x) => x._tag === "Interrupt"));
    expect(conn.received.at(-1)).toEqual({ _tag: "Interrupt", requestId: req!.id });
    // An already aborted signal sends nothing.
    const none = c.opsSubscribe(SUB, ac.signal)[Symbol.asyncIterator]();
    expect(await none.next()).toEqual({ done: true, value: undefined });
    await tick();
    expect(requests(conn.received)).toHaveLength(1);
    // A late answer for the stopped stream is dropped; the connection still serves calls.
    conn.chunk(req!.id, [{ rev: 4 }]);
    conn.succeed(req!.id, null);
    const list = c.projectList({});
    const [, call] = requests(await conn.until((f) => requests(f).length === 2));
    expect(call).toMatchObject({ tag: "project.list" });
    conn.succeed(call!.id, { projects: [] });
    expect(await list).toEqual({ projects: [] });
    expect(s.conns).toHaveLength(1);
    expect(c.stats().calls).toBe(0);
  });

  it("abort_while_consumer_holds_value_interrupts", async () => {
    // The consumer took a value and has not asked for more: the abort still stops the server.
    const s = await server();
    const c = client({ url: s.url, ticket: tickets().next });
    const ac = new AbortController();
    const it = c.opsSubscribe(SUB, ac.signal)[Symbol.asyncIterator]();
    const first = it.next();
    const conn = await s.conn();
    const [req] = requests(await conn.until((f) => requests(f).length === 1));
    conn.chunk(req!.id, [{ rev: 4 }, { rev: 5 }]);
    expect((await first).value).toEqual({ rev: 4 });
    ac.abort();
    const frames = await conn.until((f) => f.some((x) => x._tag === "Interrupt"));
    expect(frames.filter((x) => x._tag === "Interrupt")).toEqual([{ _tag: "Interrupt", requestId: req!.id }]);
    expect(await it.next()).toEqual({ done: true, value: undefined });
    await tick();
    expect(conn.received.filter((x) => x._tag === "Interrupt")).toHaveLength(1);
    expect(acks(conn.received)).toBe(0);
  });

  it("abort_while_connecting_ends_stream", async () => {
    // The embedder may hold the ticket (a reconnect it delays): an abort still ends the stream.
    const s = await server();
    let release!: (t: string) => void;
    const c = client({ url: s.url, ticket: () => new Promise((r) => (release = r)) });
    const ac = new AbortController();
    const pending = c.opsSubscribe(SUB, ac.signal)[Symbol.asyncIterator]().next();
    await tick();
    ac.abort();
    expect(await pending).toEqual({ done: true, value: undefined });
    release("t1");
    const conn = await s.conn();
    await tick();
    expect(requests(conn.received)).toEqual([]);
  });

  it("socket_close_is_transport_error", async () => {
    const s = await server();
    const t = tickets();
    const c = client({ url: s.url, ticket: t.next });
    const call = c.snapshotGet({ projectId: "p1", branch: "main" }).then(
      () => undefined,
      (e: unknown) => e,
    );
    const stream = (async () => {
      for await (const _ of c.opsSubscribe(SUB, new AbortController().signal)) void _;
    })().then(
      () => undefined,
      (e: unknown) => e,
    );
    const conn = await s.conn();
    await conn.until((f) => requests(f).length === 2);
    conn.drop();
    for (const err of [await call, await stream]) {
      expect(err).toBeInstanceOf(Error);
      expect(isFinError(err)).toBe(false);
    }
    // The next call opens a new socket with a new ticket and replays nothing.
    const again = c.snapshotGet({ projectId: "p1", branch: "other" });
    const conn2: Conn = await s.conn(1);
    const [req] = requests(await conn2.until((f) => requests(f).length === 1));
    conn2.succeed(req!.id, { rev: 1, project: {}, generation: GEN });
    expect(await again).toEqual({ rev: 1, project: {}, generation: GEN });
    expect(t.count()).toBe(2);
    expect(conn2.ticket).toBe("t2");
    expect(requests(conn2.received).map((f) => f.payload)).toEqual([{ projectId: "p1", branch: "other" }]);
  });

  it("protocol_violation_closes_the_socket", async () => {
    const s = await server();
    const c = client({ url: s.url, ticket: tickets().next });
    const call = c.projectList({}).then(
      () => undefined,
      (e: unknown) => e,
    );
    const conn = await s.conn();
    await conn.until((f) => requests(f).length === 1);
    conn.sendRaw("this is not json\n");
    const err = await call;
    expect(err).toBeInstanceOf(Error);
    expect(isFinError(err)).toBe(false);
    await conn.closed;
  });

  it("defect_frame_fails_every_open_call_with_internal", async () => {
    // As `fin` (`client.rs`, `client_stream.rs`): the server's bug, not a retryable transport
    // failure. The connection is closed; the next call opens another.
    for (const frame of [
      { _tag: "Defect", defect: "the server broke" },
      { _tag: "ClientProtocolError", error: { _tag: "RpcClientError", reason: "Protocol", message: "bad frame" } },
    ]) {
      const s = await server();
      const c = client({ url: s.url, ticket: tickets().next });
      const settle = (p: Promise<unknown>): Promise<unknown> =>
        p.then(
          () => undefined,
          (e: unknown) => e,
        );
      const a = settle(c.projectList({}));
      const b = settle(c.snapshotGet({ projectId: "p1", branch: "main" }));
      const st = settle(
        (async () => {
          for await (const _ of c.opsSubscribe(SUB, new AbortController().signal)) void _;
        })(),
      );
      const conn = await s.conn();
      await conn.until((f) => requests(f).length === 3);
      conn.send(frame);
      for (const err of [await a, await b, await st]) expect(err).toMatchObject({ code: "INTERNAL", fix: "report this as a bug in finisherd" });
      await conn.closed;
      const again = c.projectList({});
      const conn2 = await s.conn(1);
      const [req] = requests(await conn2.until((f) => requests(f).length === 1));
      conn2.succeed(req!.id, { projects: [] });
      expect(await again).toEqual({ projects: [] });
    }
  });

  it("die_exit_is_internal", async () => {
    const s = await server({ onRequest: (conn, req) => conn.send({ _tag: "Exit", requestId: req.id, exit: { _tag: "Failure", cause: [{ _tag: "Die", defect: "boom" }] } }) });
    const c = client({ url: s.url, ticket: tickets().next });
    await expect(c.projectList({})).rejects.toMatchObject({ code: "INTERNAL", details: { defect: "boom" } });
  });

  it("two_streams_interleaved", async () => {
    const s = await server();
    const c = client({ url: s.url, ticket: tickets().next });
    const ops: unknown[] = [];
    const patches: unknown[] = [];
    const runOps = (async () => {
      for await (const v of c.opsSubscribe(SUB, new AbortController().signal)) ops.push(v);
    })();
    const runPatches = (async () => {
      for await (const v of c.patchesSubscribe(SUB, new AbortController().signal)) patches.push(v);
    })();
    const conn = await s.conn();
    const reqs = requests(await conn.until((f) => requests(f).length === 2));
    const o = reqs.find((r) => r.tag === "ops.subscribe")!.id;
    const p = reqs.find((r) => r.tag === "patches.subscribe")!.id;
    conn.sendRaw(
      [
        { _tag: "Chunk", requestId: o, values: [{ rev: 4 }] },
        { _tag: "Chunk", requestId: p, values: [{ rev: 4, txId: "a" }] },
        { _tag: "Chunk", requestId: o, values: [{ rev: 5 }, { rev: 6 }] },
        { _tag: "Chunk", requestId: p, values: [{ rev: 5, txId: "b" }] },
      ]
        .map((f) => `${JSON.stringify(f)}\n`)
        .join(""),
    );
    const ackOf = (id: unknown) => (f: Frame[]) => f.filter((x) => x._tag === "Ack" && x.requestId === id).length;
    await conn.until((f) => ackOf(o)(f) === 2 && ackOf(p)(f) === 2);
    conn.succeed(p, null);
    conn.succeed(o, null);
    await Promise.all([runOps, runPatches]);
    expect(ops).toEqual([{ rev: 4 }, { rev: 5 }, { rev: 6 }]);
    expect(patches).toEqual([
      { rev: 4, txId: "a" },
      { rev: 5, txId: "b" },
    ]);
    expect(conn.received.filter((x) => x._tag === "Interrupt")).toEqual([]);
  });

  it("drop_after_queued_chunk_delivers_then_fails", async () => {
    // A chunk the consumer had not taken yet when the socket went: the value first, then the error.
    const s = await server();
    const c = client({ url: s.url, ticket: tickets().next });
    const it = c.opsSubscribe(SUB, new AbortController().signal)[Symbol.asyncIterator]();
    const first = it.next();
    const conn = await s.conn();
    const [req] = requests(await conn.until((f) => requests(f).length === 1));
    conn.chunk(req!.id, [{ rev: 4 }]);
    expect((await first).value).toEqual({ rev: 4 });
    conn.chunk(req!.id, [{ rev: 5 }]);
    await tick();
    conn.drop();
    const deadline = Date.now() + 2_000;
    while (c.stats().protocol !== undefined && Date.now() < deadline) await tick(10);
    expect(c.stats().protocol).toBeUndefined();
    expect((await it.next()).value).toEqual({ rev: 5 });
    const err = await it.next().then(
      () => undefined,
      (e: unknown) => e,
    );
    expect(err).toBeInstanceOf(Error);
    expect(isFinError(err)).toBe(false);
  });

  it("call_during_failed_open_shares_it", async () => {
    // A call made while the failed open asks `/rpc` over HTTP waits for that answer: no second
    // socket, no second ticket.
    const s = await server({ range: { min: 5, max: 6 } });
    RefusedSocket.offered = [];
    const t = tickets();
    let fetched!: () => void;
    const asked = new Promise<void>((r) => (fetched = r));
    let release!: () => void;
    const held = new Promise<void>((r) => (release = r));
    const c = client({
      url: s.url,
      ticket: t.next,
      WebSocket: RefusedSocket,
      fetch: async (url, init) => {
        fetched();
        await held;
        return fetch(url, init);
      },
    });
    const settle = (p: Promise<unknown>): Promise<unknown> =>
      p.then(
        () => undefined,
        (e: unknown) => e,
      );
    const a = settle(c.projectList({}));
    await asked;
    const b = settle(c.projectList({}));
    await tick();
    release();
    for (const err of [await a, await b]) expect(err).toMatchObject({ code: "PROTOCOL_MISMATCH" });
    expect(RefusedSocket.offered).toHaveLength(1);
    expect(t.count()).toBe(1);
  });

  it("unary_call_times_out_streams_do_not", async () => {
    const s = await server();
    const c = client({ url: s.url, ticket: tickets().next, callTimeoutMs: 80 });
    const ops: unknown[] = [];
    const run = (async () => {
      for await (const v of c.opsSubscribe(SUB, new AbortController().signal)) ops.push(v);
    })();
    const conn = await s.conn();
    await conn.until((f) => requests(f).length === 1);
    // `fin`'s code for a server that does not answer in time (`crates/fin/src/client.rs`).
    await expect(c.projectList({})).rejects.toMatchObject({ code: "SERVER_TIMEOUT", details: { tag: "project.list", timeoutMs: 80 } });
    // The timed-out call is stopped on the server and forgotten at once (only the stream runs);
    // a late answer is dropped and does not reach the next call.
    const [sub, list] = requests(await conn.until((f) => f.some((x) => x._tag === "Interrupt")));
    expect(conn.received.filter((x) => x._tag === "Interrupt")).toEqual([{ _tag: "Interrupt", requestId: list!.id }]);
    expect(c.stats().calls).toBe(1);
    conn.succeed(list!.id, { projects: [] });
    const next = c.projectList({});
    const [, , again] = requests(await conn.until((f) => requests(f).length === 3));
    conn.succeed(again!.id, { projects: ["p2"] });
    await expect(next).resolves.toEqual({ projects: ["p2"] });
    expect(c.stats().calls).toBe(1);
    // The stream outlives the call's timeout.
    await tick(120);
    conn.chunk(sub!.id, [{ rev: 4 }]);
    await conn.until((f) => acks(f) === 1);
    conn.succeed(sub!.id, null);
    await run;
    expect(ops).toEqual([{ rev: 4 }]);
    expect(c.stats().calls).toBe(0);
  });

  it("unary_call_times_out_while_the_socket_opens", async () => {
    // The ticket is still being minted when the timeout fires: the call fails, and the socket
    // that opens afterwards carries no request for it.
    const s = await server({ onRequest: (conn, req) => conn.succeed(req.id, {}) });
    let release!: (t: string) => void;
    const c = client({ url: s.url, ticket: () => new Promise((r) => (release = r)), callTimeoutMs: 50 });
    await expect(c.projectList({})).rejects.toMatchObject({ code: "SERVER_TIMEOUT", details: { tag: "project.list" } });
    release("t1");
    const conn = await s.conn();
    await tick();
    expect(requests(conn.received)).toEqual([]);
    expect(c.stats().calls).toBe(0);
    // A socket that never opens at all: the timeout covers it too.
    class SilentSocket extends EventTarget {
      readonly protocol = "";
      binaryType = "blob";
      send(): void {}
      close(): void {}
    }
    const hung = client({ url: s.url, ticket: tickets().next, WebSocket: SilentSocket, callTimeoutMs: 50 });
    await expect(hung.projectList({})).rejects.toMatchObject({ code: "SERVER_TIMEOUT" });
  });

  it("server_timeout_fix_names_the_txId_only_for_a_commit", async () => {
    const s = await server();
    const c = client({ url: s.url, ticket: tickets().next, callTimeoutMs: 50 });
    const tx = { txId: "x", author: "a", branch: "main", baseRev: 3, schemaVersion: 8, ops: [] };
    const fix = (p: Promise<unknown>): Promise<string> => p.then(() => "", (e: { fix?: string }) => e.fix ?? "");
    const [list, commit] = await Promise.all([fix(c.projectList({})), fix(c.txCommit(tx as never))]);
    expect(list).toMatch(/responsive/);
    expect(list).not.toMatch(/txId|commit/);
    expect(commit).toMatch(/same txId/);
  });

  it("unencodable_payload_registers_nothing", async () => {
    const s = await server({ onRequest: (conn, req) => conn.succeed(req.id, {}) });
    const c = client({ url: s.url, ticket: tickets().next });
    await c.projectList({});
    await expect(c.projectList({ n: 1n } as never)).rejects.toBeInstanceOf(TypeError);
    expect(c.stats().calls).toBe(0);
    const bad = c.opsSubscribe({ ...SUB, n: 1n } as never, new AbortController().signal)[Symbol.asyncIterator]();
    await expect(bad.next()).rejects.toBeInstanceOf(TypeError);
    expect(c.stats().calls).toBe(0);
    await c.projectList({});
    await tick();
    const conn = await s.conn();
    expect(requests(conn.received)).toHaveLength(2);
    expect(conn.received.filter((x) => x._tag === "Interrupt")).toEqual([]);
  });

  it("close_while_ticket_pending", async () => {
    const s = await server();
    let release!: (t: string) => void;
    let asked = 0;
    const c = client({
      url: s.url,
      ticket: () => (asked++, new Promise((r) => (release = r))),
    });
    const call = c.projectList({}).then(
      () => undefined,
      (e: unknown) => e,
    );
    await tick();
    expect(asked).toBe(1);
    c.close();
    release("t1");
    const err = await call;
    expect(err).toBeInstanceOf(Error);
    expect(isFinError(err)).toBe(false);
    await tick();
    expect(s.conns).toHaveLength(0);
    expect(asked).toBe(1);
  });

  it("close_is_final", async () => {
    const s = await server({ onRequest: (conn, req) => conn.succeed(req.id, {}) });
    const c = client({ url: s.url, ticket: tickets().next });
    await c.projectList({});
    c.close();
    await (await s.conn()).closed;
    await expect(c.projectList({})).rejects.toBeInstanceOf(Error);
    expect(s.conns).toHaveLength(1);
  });
});
