// A whole remote-ingest server side for the abuse corpus (plan 2026-11-28-remote-ingest Task 11):
// `IngestApi` over a real control store and staging root, the chunk route on one listener (the
// loopback one, plain HTTP; or a remote one, TLS with the remote Host policy and its per-address
// cap), the finish (fin-node's real placement) and the sweeper. The volumes, the device roots and
// the clock of the sessions are fakes the test moves; the body clock is real (no test here waits
// on it).
import { mkdirSync, mkdtempSync, realpathSync, rmSync, statSync } from "node:fs";
import { Agent, type IncomingHttpHeaders, request } from "node:http";
import { Agent as HttpsAgent, request as httpsRequest } from "node:https";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { INGEST_DEFAULTS, type IngestBeginRequest, type Principal, SCOPES } from "@finisher/contracts";
import {
  generateIdentityKey,
  ingestDiscard,
  ingestFinish,
  ingestFinishFromTemp,
  ingestOpen,
  ingestPlacedName,
  ingestRemovePlaced,
  ingestResume,
  ingestSweepTemps,
  ingestWrite,
  probeBeneath,
  selfSignedCert,
} from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import type { ChainProjects } from "../../src/chain/resolve.ts";
import { type ControlStore, openControlStore } from "../../src/control/db.ts";
import type { AuditInput } from "../../src/control/audit.ts";
import { type ListenerPolicy, loopbackHosts, loopbackPolicy, MAX_UNAUTHENTICATED, PER_ADDRESS } from "../../src/http/policy.ts";
import { IngestApi } from "../../src/ingest/api.ts";
import { IngestFinisher, reachOf } from "../../src/ingest/finish.ts";
import { IngestFlights, makeIngestHttp } from "../../src/ingest/http.ts";
import type { Volume } from "../../src/ingest/quota.ts";
import { IngestStore } from "../../src/ingest/store.ts";
import { IngestSweeper } from "../../src/ingest/sweep.ts";
import { IngestTokens } from "../../src/ingest/tokens.ts";
import { makeTicketedWebSocketServer } from "../../src/upgrade.ts";
import { type Content, GIB, MIB } from "./ingest-content.ts";

export const PROJECT = "01project0000000000000000p";
export const device = (n: number): Principal => ({ kind: "device", id: `01device${String(n).padStart(18, "0")}`, scopes: [...SCOPES], projects: "*", branches: "*", human: true });
export type ListenerKind = "loopback" | "remote";
export const LISTENERS: ReadonlyArray<ListenerKind> = ["loopback", "remote"];

export interface Got {
  readonly status: number;
  readonly headers: IncomingHttpHeaders;
  readonly body: Buffer;
}

export interface Session {
  readonly session: string;
  readonly token: string;
  readonly content: Content;
}

const rigs: Array<{ close(): Promise<void> }> = [];

/** Closes every rig made since the last call (an `afterEach`). */
export async function closeIngestRigs(): Promise<void> {
  for (const r of rigs.splice(0)) await r.close();
}

export interface IngestRigOptions {
  readonly chunkBytes?: number;
  /** The staging and project volumes (one volume, with room, by default). */
  readonly volumes?: { staging: Volume; project: Volume };
}

export async function ingestRig(kind: ListenerKind, o: IngestRigOptions = {}) {
  const tmp = realpathSync(mkdtempSync(join(tmpdir(), "ingest-abuse-")));
  const serverData = join(tmp, "sd");
  mkdirSync(serverData, { mode: 0o700 });
  const stagingDir = join(serverData, "ingest");
  mkdirSync(stagingDir, { mode: 0o700 });
  const roots = join(tmp, "roots");
  const projectDir = join(roots, "Project");
  mkdirSync(projectDir, { recursive: true });
  const clock = { now: 1_800_000_000_000 };
  const control: ControlStore = openControlStore(serverData, { serverId: "sid-1", checkpoint: false, clock: () => clock.now });
  const store = new IngestStore(control.db, () => clock.now);
  const live = new Set([device(1).id, device(2).id]);
  const open = new Set([PROJECT]);
  const audits: AuditInput[] = [];
  const logs: string[] = [];
  const volumes = o.volumes ?? { staging: { free: 4096 * GIB, total: 8192 * GIB, dev: "1" }, project: { free: 4096 * GIB, total: 8192 * GIB, dev: "1" } };
  // No free-space reserve: the tests set the volumes' room themselves.
  const settings = () => ({ ...INGEST_DEFAULTS, chunkBytes: o.chunkBytes ?? MIB, reserveBytes: 0, reservePercent: 0 });
  const volume = async (p: string) => (p.startsWith(stagingDir) ? volumes.staging : volumes.project);
  const api = new IngestApi({
    control,
    store,
    tokens: new IngestTokens(),
    stagingDir,
    settings,
    now: () => clock.now,
    volume,
    storageOf: async () => "local",
    rootIdentity: async (dir) => {
      const s = statSync(dir, { bigint: true });
      return { dev: s.dev, ino: s.ino };
    },
    fingerprintAt: async (root, path) => (JSON.parse(await probeBeneath(root, path)) as { fingerprint: string }).fingerprint,
    placedName: ingestPlacedName,
    staging: { open: ingestOpen, discard: ingestDiscard, resume: ingestResume },
    deviceLive: (id) => live.has(id),
    audit: { append: (e) => void audits.push(e) },
    log: (m) => void logs.push(m),
  });
  // The chain's view: the project's folder, a device's roots (the project roots, the open project's).
  const projects = {
    isOpen: (id: string) => open.has(id),
    dirOf: (id: string) => (id === PROJECT ? projectDir : undefined),
    allowedRoots: () => Effect.sync(() => [roots, ...(open.has(PROJECT) ? [projectDir] : [])]),
    resolveBranch: () => Effect.succeed("main"),
    branches: () => Effect.succeed([]),
  } as unknown as ChainProjects;
  const native = { finish: ingestFinish, fromTemp: ingestFinishFromTemp, resume: ingestResume, discard: ingestDiscard, removePlaced: ingestRemovePlaced };
  const hooks: { finish?: typeof ingestFinish } = {};
  const finisher = new IngestFinisher({
    api,
    store,
    stagingDir,
    settings,
    volume,
    reach: reachOf(projects),
    projectOpen: (id) => open.has(id),
    deviceLive: (id) => live.has(id),
    native: { ...native, finish: (r) => (hooks.finish ?? ingestFinish)(r) },
    log: (m) => void logs.push(m),
  });
  const flights = new IngestFlights();
  const sweeper = new IngestSweeper({
    api,
    store,
    stagingDir,
    settings,
    now: () => clock.now,
    flights,
    projectKnown: (id) => id === PROJECT,
    projectFolder: async (id) => (id === PROJECT ? projectDir : undefined),
    native: { discard: ingestDiscard, sweepTemps: ingestSweepTemps },
    log: (m) => void logs.push(m),
  });
  const finishes: Array<Promise<void>> = [];
  let port = 0;
  const policy: ListenerPolicy =
    kind === "loopback"
      ? loopbackPolicy(() => port, () => [])
      : { name: "remote", hosts: () => [...loopbackHosts(port), `phone-server.example:${port}`], origins: () => [], maxUnauthenticated: MAX_UNAUTHENTICATED, perAddress: PER_ADDRESS };
  const handler = makeIngestHttp({ sessions: api, write: ingestWrite, projectOpen: (id) => open.has(id), flights, onPlacing: (s) => void finishes.push(finisher.placing(s)), log: (m) => void logs.push(m) }, policy);
  const scope = Effect.runSync(Scope.make());
  const tls = kind === "remote" ? (() => {
    const key = generateIdentityKey().pem;
    return { key, cert: selfSignedCert(key, ["127.0.0.1"], 2) };
  })() : undefined;
  const built = await Effect.runPromise(
    Scope.provide(makeTicketedWebSocketServer({ check: () => ({ ok: false, status: 401, reason: "badTicket" }), maxPayload: 1024, policy, ingest: handler, ...(policy.perAddress === undefined ? {} : { perAddress: policy.perAddress }), ...(tls === undefined ? {} : { tls }) }), scope),
  );
  port = built.port;
  const agents: Array<{ destroy(): void }> = [];

  /** A request on `agent` (a fresh socket without one), read whole. */
  const call = (method: string, path: string, headers: Record<string, string>, body?: Buffer, agent?: Agent): Promise<Got> =>
    new Promise<Got>((resolve, reject) => {
      const send = tls === undefined ? request : httpsRequest;
      const expect = body !== undefined && body.length > 0 ? { expect: "100-continue" } : {};
      const req = send({ host: "127.0.0.1", port, method, path, headers: { host: `127.0.0.1:${port}`, ...expect, ...headers }, agent: agent ?? false, rejectUnauthorized: false }, (res) => {
        const chunks: Buffer[] = [];
        res.on("data", (c: Buffer) => chunks.push(c));
        res.on("end", () => resolve({ status: res.statusCode ?? 0, headers: res.headers, body: Buffer.concat(chunks) }));
        res.on("error", reject);
      });
      req.on("error", reject);
      if ("expect" in expect) {
        req.on("continue", () => req.end(body));
        req.flushHeaders();
      } else req.end(body);
    });

  const agent = (): Agent => {
    const a = tls === undefined ? new Agent({ keepAlive: true, maxSockets: 1 }) : new HttpsAgent({ keepAlive: true, maxSockets: 1, rejectUnauthorized: false });
    agents.push(a);
    return a as Agent;
  };

  const begin = async (p: Principal, content: Content, over: Partial<IngestBeginRequest> = {}): Promise<Session> => {
    const r = await Effect.runPromise(api.begin(p, { projectId: PROJECT, name: "clip.mp4", bytes: content.size, contentHash: content.hash, ...over }, { id: PROJECT, dir: projectDir }));
    if (r.kind !== "session") throw new Error("expected a session");
    return { session: r.session, token: r.token, content };
  };
  const beginExit = (p: Principal, req: IngestBeginRequest) => Effect.runPromiseExit(api.begin(p, req, { id: PROJECT, dir: projectDir }));

  const headersOf = (s: Session, offset: number, len: number, over: Record<string, string> = {}): Record<string, string> => ({
    "ingest-token": s.token,
    "ingest-offset": String(offset),
    "ingest-chunk-hash": s.content.chunkHash(offset, len),
    "content-type": "application/octet-stream",
    "content-length": String(len),
    ...over,
  });
  const put = (s: Session, offset: number, len: number, a?: Agent, over: Record<string, string> = {}) => call("PUT", `/ingest/${s.session}`, headersOf(s, offset, len, over), s.content.slice(offset, len), a);
  const head = (s: Session, token = s.token, a?: Agent) => call("HEAD", `/ingest/${s.session}`, { "ingest-token": token }, undefined, a);
  /** Every chunk of `s` in order; the statuses. */
  const upload = async (s: Session, a?: Agent): Promise<number[]> => {
    const out: number[] = [];
    const chunk = settings().chunkBytes;
    for (let at = 0; at < s.content.size; at += chunk) out.push((await put(s, at, Math.min(chunk, s.content.size - at), a)).status);
    return out;
  };
  /** A PUT whose body the test writes piece by piece; `result` its answer or the error that ended it. */
  const hold = (s: Session, offset: number, len: number) => {
    const send = tls === undefined ? request : httpsRequest;
    let resolve!: (g: { status: number; code?: string } | Error) => void;
    const result = new Promise<{ status: number; code?: string } | Error>((r) => (resolve = r));
    const req = send({ host: "127.0.0.1", port, method: "PUT", path: `/ingest/${s.session}`, headers: { host: `127.0.0.1:${port}`, ...headersOf(s, offset, len) }, agent: false, rejectUnauthorized: false }, (res) => {
      const chunks: Buffer[] = [];
      res.on("data", (c: Buffer) => chunks.push(c));
      res.on("end", () => {
        const text = Buffer.concat(chunks).toString("utf8");
        const code = text === "" ? undefined : (JSON.parse(text) as { error?: { code?: string } }).error?.code;
        resolve({ status: res.statusCode ?? 0, ...(code === undefined ? {} : { code }) });
      });
      res.on("error", (e) => resolve(e));
    });
    req.on("error", (e) => resolve(e));
    req.flushHeaders();
    agents.push(req);
    return { req, result };
  };
  /** Waits for every finish the route started. */
  const settled = async () => {
    for (let n = 0; n < finishes.length; ) {
      const now = finishes.length;
      await Promise.all(finishes.slice(n));
      n = now;
    }
  };

  const rig = {
    kind,
    tmp,
    serverData,
    stagingDir,
    roots,
    projectDir,
    clock,
    control,
    store,
    api,
    live,
    open,
    audits,
    logs,
    volumes,
    finisher,
    sweeper,
    flights,
    hooks,
    port: () => port,
    call,
    agent,
    begin,
    beginExit,
    put,
    head,
    upload,
    hold,
    settled,
    staged: (s: Session) => join(stagingDir, s.session),
    async close() {
      for (const a of agents.splice(0)) a.destroy();
      await Effect.runPromise(Scope.close(scope, Exit.void));
      await control.close();
      rmSync(tmp, { recursive: true, force: true });
    },
  };
  rigs.push(rig);
  return rig;
}

export type IngestRig = Awaited<ReturnType<typeof ingestRig>>;
