// The client-path run's page side (#317, arch D49): `window.__harness.clientPath`, loaded on its
// first call (`harness.ts`). It is a client page as sub-project 9 will make one, from the shipped
// pieces only: the wire client (`ws-client.ts`) on a ticketed WebSocket, `PreviewSession` over
// the wasm `Session`, and `patches.subscribe` beside it. The spec (`specs/client-path.spec.ts`)
// runs the steps in order and asserts what each one reports; the page holds the run's state.
//
// The ticket comes from the test runner (`window.__finTicket`, exposed by the spec): the page never
// holds a credential. `holdTickets` holds every new socket until `releaseTickets`, so a dropped
// socket (`dropSocket`) reconnects only when the spec says so.
//
// Compiled by the harness build next to `dist/`'s own modules: `./rpc/…` and `./session/…` are
// `src/`'s (one virtual directory, `rootDirs`), the wasm glue is `dist/wasm/` (loaded by URL).
import type { CommittedTx, PatchRecord } from "@finisher/core-types";
import { connect, type WebSocketConstructor, type WebSocketLike, type WireClient } from "./rpc/ws-client.ts";
import type { SnapshotGetResult } from "./session/rpc.ts";
import { PreviewSession, type SessionEvent, type SessionHandle } from "./session/snapshot.ts";

/** What the run uses of the wasm `Session` (`fin-wasm` bindings). */
export interface WasmSession extends SessionHandle {
  stateHash(): string;
  frameHash(timeline: string, t: string): string;
  free(): void;
}
interface WasmGlue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  Session: { fromSnapshot(projectJson: string, rev: number, generationJson: string | undefined): WasmSession };
}

export interface Generation {
  readonly incarnation: string;
  readonly n: number;
}

export interface ConnectReport {
  readonly protocolVersion: number;
  readonly protocol?: { readonly min: number; readonly max: number } | undefined;
  readonly capabilities: readonly string[];
  /** The socket's subprotocol: the version the server picked. */
  readonly subprotocol: string | undefined;
  /** What the client offered. */
  readonly clientRange: { readonly min: number; readonly max: number };
}

export interface OpenReport {
  readonly created: { readonly projectId: string; readonly rev: number };
  readonly opened: { readonly projectId: string; readonly rev: number };
  /** The project's `project.list` entry. */
  readonly listed?: { readonly projectId: string; readonly open: boolean; readonly dir?: string | undefined } | undefined;
}

export interface SubscribeReport {
  readonly epoch: number;
  readonly rev: number;
  readonly generation: Generation;
  /** What `patches.subscribe` was opened from. */
  readonly patches: { readonly fromRev: number; readonly generation: Generation };
  readonly timeline: string;
  readonly errors: readonly string[];
}

export interface Seen {
  /** The session's `applied` event of the record. */
  readonly applied: { readonly epoch: number; readonly rev: number };
  /** The patch record of the same rev: its upserts and removes, by kind and id. */
  readonly patch: { readonly upserts: ReadonlyArray<{ kind: string; id: string }>; readonly removes: ReadonlyArray<{ kind: string; id: string }> };
}

export interface CommitReport extends Seen {
  readonly rev: number;
  readonly bindings: Readonly<Record<string, string>>;
}

export interface StateReport {
  readonly rev: number;
  readonly hash: string;
  /** A fresh `snapshot.get`, read into a new wasm `Session`. */
  readonly freshRev: number;
  readonly freshHash: string;
}

export interface FrameReport {
  /** The session's rev when it hashed. */
  readonly rev: number;
  /** The rev the server planned at. */
  readonly serverRev: number;
  /** In the server's `at` order: the session's plan hash and the server's. */
  readonly frames: ReadonlyArray<{ readonly at: string; readonly local: string; readonly server: string }>;
}

export interface CloseReport {
  readonly errors: readonly string[];
  readonly skipped: number;
}

export interface ClientPath {
  connect(url: string): Promise<ConnectReport>;
  open(name: string): Promise<OpenReport>;
  subscribe(projectId: string): Promise<SubscribeReport>;
  commit(ops: readonly unknown[]): Promise<CommitReport>;
  /** Waits for the record at `rev` (another writer's) to be applied (and its patch, unless `patches: false`). */
  follow(rev: number, o?: { patches?: boolean }): Promise<Partial<Seen> & Pick<Seen, "applied">>;
  state(): Promise<StateReport>;
  frames(times: readonly string[]): Promise<FrameReport>;
  /** The session's current epoch (handles taken so far). */
  epoch(): Promise<number>;
  holdTickets(): Promise<void>;
  /** Closes the live socket under the session (as a network drop would). */
  dropSocket(): Promise<void>;
  releaseTickets(): Promise<void>;
  /** Waits for the session's next `snapshot` event after `epoch`. */
  resnapshot(epoch: number): Promise<SessionEvent>;
  close(): Promise<CloseReport>;
}

declare global {
  interface Window {
    /** Exposed by the spec: a fresh `auth.ticket` minted by the test runner. */
    __finTicket?: () => Promise<string>;
  }
}

const BRANCH = "main";
/** A unary call's limit here: a frame job on a software adapter of a loaded machine is slow. */
const CALL_TIMEOUT_MS = 120_000;
const WAIT_MS = 60_000;
/** Not a literal: the glue is `dist/wasm/`'s, which the type check never sees. */
const WASM_GLUE: string = "./wasm/fin_wasm.js";

interface Run {
  client: WireClient;
  /** Every socket the client opened, with the subprotocols it offered. */
  sockets: Array<{ ws: WebSocketLike; offered: readonly string[] }>;
  projectId?: string;
  session?: PreviewSession<WasmSession>;
  wasm?: WasmGlue;
  last?: SnapshotGetResult;
  timeline?: string;
  schemaVersion?: number;
  patchAbort?: AbortController;
  patchLoop?: Promise<void>;
  /** Set by `dropSocket`: the patch stream's end after it is expected. */
  dropped: boolean;
}

const events: SessionEvent[] = [];
const patches: PatchRecord[] = [];
const errors: string[] = [];
let run: Run | undefined;
let held: { promise: Promise<void>; release(): void } | undefined;

addEventListener("error", (e) => errors.push(`error: ${e.message}`));
addEventListener("unhandledrejection", (e) => errors.push(`unhandledrejection: ${describe(e.reason)}`));

function describe(e: unknown): string {
  if (typeof e === "object" && e !== null && typeof (e as { code?: unknown }).code === "string") return `${(e as { code: string }).code}: ${(e as { message?: string }).message ?? ""}`;
  return e instanceof Error ? `${e.name}: ${e.message}` : String(e);
}

function need<T>(v: T | undefined, what: string): T {
  if (v === undefined) throw new Error(`the client path has no ${what} yet: run the earlier steps first`);
  return v;
}

/** Polls `find` until it gives a value; throws naming `what` after `ms`. */
async function waitFor<T>(what: string, find: () => T | undefined, ms = WAIT_MS): Promise<T> {
  const deadline = performance.now() + ms;
  for (;;) {
    const v = find();
    if (v !== undefined) return v;
    if (performance.now() > deadline) throw new Error(`timed out after ${ms} ms waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 20));
  }
}

/** The errors so far: the page's own, the session's final ones and a patch stream that ended unasked. */
const errorsNow = (): string[] => [...errors, ...events.flatMap((e) => (e.type === "error" ? [`session: ${describe(e.error)}`] : []))];

async function ticket(): Promise<string> {
  while (held !== undefined) await held.promise;
  const mint = window.__finTicket;
  if (mint === undefined) throw new Error("window.__finTicket is not exposed: the spec mints the tickets");
  return mint();
}

async function loadWasm(): Promise<WasmGlue> {
  const glue = (await import(new URL(WASM_GLUE, import.meta.url).href)) as WasmGlue;
  await glue.default({ module_or_path: new URL("./wasm/fin_wasm_bg.wasm", import.meta.url) });
  return glue;
}

async function connectStep(url: string): Promise<ConnectReport> {
  if (run !== undefined) throw new Error("connect runs once");
  const sockets: Run["sockets"] = [];
  // The browser's own WebSocket, each one kept so that `dropSocket` can close the live one.
  const Tracked = class extends WebSocket {
    constructor(u: string, protocols: string[]) {
      super(u, protocols);
      sockets.push({ ws: this, offered: [...protocols] });
    }
  } as unknown as WebSocketConstructor;
  const client = connect({ url, ticket, WebSocket: Tracked, callTimeoutMs: CALL_TIMEOUT_MS });
  run = { client, sockets, dropped: false };
  const hello = await client.serverHello({});
  const picked = client.stats().protocol;
  // The `finisher.v<n>` versions offered (the ticket is the other subprotocol).
  const versions = (sockets[0]?.offered ?? []).flatMap((p) => {
    const m = /^finisher\.v(\d+)$/.exec(p);
    return m === null ? [] : [Number(m[1])];
  });
  return {
    protocolVersion: hello.protocolVersion,
    protocol: hello.protocol,
    capabilities: [...hello.capabilities],
    subprotocol: picked === "" ? undefined : picked,
    clientRange: { min: Math.min(...versions), max: Math.max(...versions) },
  };
}

async function openStep(name: string): Promise<OpenReport> {
  const { client } = need(run, "connection");
  const created = await client.projectCreate({ name, rate: "30" });
  const opened = await client.projectOpen({ projectId: created.projectId });
  const { projects } = await client.projectList({});
  const entry = projects.find((p) => p.projectId === created.projectId);
  need(run, "connection").projectId = opened.projectId;
  return {
    created: { projectId: created.projectId, rev: created.rev },
    opened: { projectId: opened.projectId, rev: opened.rev },
    listed: entry === undefined ? undefined : { projectId: entry.projectId, open: entry.open, dir: entry.dir },
  };
}

async function subscribeStep(projectId: string): Promise<SubscribeReport> {
  const r = need(run, "connection");
  if (r.projectId !== projectId) throw new Error(`the page opened ${r.projectId ?? "no project"}, not ${projectId}`);
  const wasm = (r.wasm ??= await loadWasm());
  const rpc = {
    snapshotGet: async (p: Parameters<WireClient["snapshotGet"]>[0]) => {
      const snap = await r.client.snapshotGet(p);
      r.last = snap;
      return snap;
    },
    opsSubscribe: (p: Parameters<WireClient["opsSubscribe"]>[0], signal: AbortSignal) => r.client.opsSubscribe(p, signal),
  };
  const session = PreviewSession.start({ rpc, projectId, branch: BRANCH, fromSnapshot: (json, rev, generation) => wasm.Session.fromSnapshot(json, rev, generation) });
  session.on((e) => events.push(e));
  r.session = session;
  await session.ready;
  const handle = session.current();
  const generation = JSON.parse(need(handle.generation, "generation")) as Generation;
  const project = need(r.last, "snapshot").project as { schemaVersion: number; timelines: ReadonlyArray<{ id: string }> };
  r.timeline = need(project.timelines[0]?.id, "timeline");
  r.schemaVersion = project.schemaVersion;
  // The patch stream beside the session, from the same rev and generation (arch D50, #320).
  const from = { fromRev: handle.rev, generation };
  const abort = new AbortController();
  r.patchAbort = abort;
  r.patchLoop = (async () => {
    try {
      for await (const rec of r.client.patchesSubscribe({ projectId, branch: BRANCH, ...from }, abort.signal)) patches.push(rec);
      if (!abort.signal.aborted && !r.dropped) errors.push("patches.subscribe ended");
    } catch (e) {
      if (!r.dropped) errors.push(`patches.subscribe: ${describe(e)}`);
    }
  })();
  return { epoch: session.epoch, rev: handle.rev, generation, patches: from, timeline: r.timeline, errors: errorsNow() };
}

const ref = (u: { kind: string; id: string }) => ({ kind: u.kind, id: u.id });

/** The session's `applied` event of `rev` in the current epoch, and (unless not asked) the patch record of `rev`. */
async function seen(rev: number, withPatch: boolean): Promise<Partial<Seen> & Pick<Seen, "applied">> {
  const session = need(need(run, "connection").session, "session");
  const applied = await waitFor(`the applied event of rev ${rev}`, () => events.find((e) => e.type === "applied" && e.rev === rev && e.epoch === session.epoch));
  const out = { applied: { epoch: (applied as { epoch: number }).epoch, rev } };
  if (!withPatch) return out;
  const rec = await waitFor(`the patch record of rev ${rev}`, () => patches.find((p) => p.rev === rev));
  return { ...out, patch: { upserts: (rec.upserts ?? []).map(ref), removes: (rec.removes ?? []).map(ref) } };
}

async function commitStep(ops: readonly unknown[]): Promise<CommitReport> {
  const r = need(run, "connection");
  const handle = need(r.session, "session").current();
  const generation = JSON.parse(need(handle.generation, "generation")) as Generation;
  const tx = { txId: crypto.randomUUID(), author: "client-path", branch: BRANCH, baseRev: handle.rev, schemaVersion: need(r.schemaVersion, "schema version"), ops };
  const record: CommittedTx = await r.client.txCommit({ projectId: need(r.projectId, "project"), tx, generation });
  const s = (await seen(record.rev, true)) as Seen;
  return { rev: record.rev, bindings: { ...record.bindings }, ...s };
}

async function stateStep(): Promise<StateReport> {
  const r = need(run, "connection");
  const session = need(r.session, "session");
  const snap = await r.client.snapshotGet({ projectId: need(r.projectId, "project"), branch: BRANCH });
  // The session may still be applying the head's last records: give it the time to.
  await waitFor(`the session at rev ${snap.rev}`, () => (session.current().rev >= snap.rev ? true : undefined), 10_000).catch(() => undefined);
  const fresh = need(r.wasm, "wasm").Session.fromSnapshot(JSON.stringify(snap.project), snap.rev, JSON.stringify(snap.generation));
  try {
    const handle = session.current();
    return { rev: handle.rev, hash: handle.stateHash(), freshRev: snap.rev, freshHash: fresh.stateHash() };
  } finally {
    fresh.free();
  }
}

/** `media.previewFrames`' answer as far as the frame step reads it (the contracts type it `unknown`). */
function previewFramesOf(v: unknown): { rev: number; frames: Array<{ at: string; plan: string }> } {
  const o = v as { rev?: unknown; frames?: unknown } | null;
  if (typeof o?.rev !== "number" || !Array.isArray(o.frames)) throw new Error(`media.previewFrames answered ${JSON.stringify(v)}`);
  const frames = o.frames.map((f: unknown) => {
    const g = f as { at?: unknown; plan?: unknown } | null;
    if (typeof g?.at !== "string" || typeof g.plan !== "string") throw new Error(`a media.previewFrames frame is ${JSON.stringify(f)}`);
    return { at: g.at, plan: g.plan };
  });
  return { rev: o.rev, frames };
}

async function framesStep(times: readonly string[]): Promise<FrameReport> {
  const r = need(run, "connection");
  const timeline = need(r.timeline, "timeline");
  const answer = previewFramesOf(await r.client.mediaPreviewFrames({ projectId: need(r.projectId, "project"), timeline, branch: BRANCH, at: [...times] }));
  const handle = need(r.session, "session").current();
  // Stage 1: the plan hashes. The session plans each time the server answered, as the server did.
  const frames = answer.frames.map((f) => ({ at: f.at, local: handle.frameHash(timeline, f.at), server: f.plan }));
  return { rev: handle.rev, serverRev: answer.rev, frames };
}

async function closeStep(): Promise<CloseReport> {
  const r = need(run, "connection");
  await r.session?.close();
  r.patchAbort?.abort();
  await r.patchLoop;
  const { skipped } = r.client.stats();
  r.client.close();
  run = undefined;
  return { errors: errorsNow(), skipped };
}

/**
 * `fns` with each rejection an `Error`: a coded error (`FinErrorLike`) is a plain object, which
 * `page.evaluate` reports as "Object"; its code, message and details are what the spec should show.
 */
function readable<T extends object>(fns: T): T {
  const out: Record<string, unknown> = {};
  for (const [name, fn] of Object.entries(fns) as Array<[string, (...a: unknown[]) => Promise<unknown>]>) {
    out[name] = async (...args: unknown[]) => {
      try {
        return await fn(...args);
      } catch (e) {
        if (e instanceof Error) throw e;
        throw new Error(`${name}: ${describe(e)} ${JSON.stringify((e as { details?: unknown } | null)?.details ?? {})}`);
      }
    };
  }
  return out as T;
}

export const clientPath: ClientPath = readable({
  connect: connectStep,
  open: openStep,
  subscribe: subscribeStep,
  commit: commitStep,
  follow: (rev: number, o?: { patches?: boolean }) => seen(rev, o?.patches !== false),
  state: stateStep,
  frames: framesStep,
  epoch: async () => need(need(run, "connection").session, "session").epoch,
  holdTickets: async () => {
    if (held !== undefined) return;
    let release!: () => void;
    const promise = new Promise<void>((resolve) => (release = resolve));
    held = { promise, release };
  },
  dropSocket: async () => {
    const r = need(run, "connection");
    const live = need(r.sockets.at(-1), "socket");
    r.dropped = true;
    live.ws.close();
  },
  releaseTickets: async () => {
    const h = held;
    held = undefined;
    h?.release();
  },
  resnapshot: (epoch: number) => waitFor(`a snapshot after epoch ${epoch}`, () => events.find((e) => e.type === "snapshot" && e.epoch > epoch)),
  close: closeStep,
} satisfies ClientPath);
