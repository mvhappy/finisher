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
//
// The skew rows (#317, `specs/skew.spec.ts`) drive the same page: `subscribe` can take the
// session and wasm modules from another folder of the served directory (`n-1/`, the pinned
// previous client's production modules, `skew.ts`), `commitGuarded` writes through
// `session/write.ts`, `send` makes a raw `tx.commit`, and `probe` reports what the client
// ended with.
import type { CommittedTx, PatchRecord, Project } from "@finisher/core-types";
import { drawAt, type DrawnReport, type MountedReport, mountOnRun, unmount } from "./client-frame.ts";
import { holdable, pendingClose, pendingPage, type PendingPage } from "./client-pending.ts";
import { presenceClose, presencePage, type PresencePage } from "./client-presence.ts";
import { connect, type WebSocketConstructor, type WebSocketLike, type WireClient } from "./rpc/ws-client.ts";
import type { SnapshotGetResult } from "./session/rpc.ts";
import { PreviewSession, type SessionEvent, type SessionHandle } from "./session/snapshot.ts";
import { commitGuarded, type WritableHandle } from "./session/write.ts";

/** What the run uses of the wasm `Session` (`fin-wasm` bindings). */
export interface WasmSession extends SessionHandle {
  stateHash(): string;
  frameHash(timeline: string, t: string): string;
  /** What the player reads of it (`SessionLike`, the frame step's drawn half). */
  frameJson(timeline: string, t: string): string;
  audioJson(timeline: string, from: string, to: string): string;
  timelineJson(timeline: string): string;
  /** This tree's build has it; the pinned previous one may not. */
  writable?(): void;
  free(): void;
}
interface WasmGlue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  /** The model schema the module writes at (absent from a build before #720's harness rows). */
  schemaVersion?(): number;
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
  /** The schema version the server stored the record's tx at (the guarded commit reports it). */
  readonly schemaVersion?: number;
  /** The record's reader floor as served (`minSchemaVersion`, #637; absent when it equals the version). */
  readonly minSchemaVersion?: number | undefined;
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

/** A coded error as the page saw it. */
export interface Failure {
  readonly code: string;
  readonly message: string;
  readonly details?: unknown;
}

/** What the client ended with (the skew rows). */
export interface ProbeReport {
  /** The session's events by type. */
  readonly events: { readonly snapshot: number; readonly applied: number; readonly error: number };
  readonly last?: SessionEvent | undefined;
  /** The session's final error, if it stopped. */
  readonly error?: Failure | undefined;
  /** The page's last failed step, with its code. */
  readonly failure?: (Failure & { readonly step: string }) | undefined;
  /** `snapshot.get` calls the session made. */
  readonly snapshotGets: number;
  /** `tx.commit` request frames written to the socket so far. */
  readonly txCommitFrames: number;
  /** The `tx.schemaVersion` each of those frames carried, in order. */
  readonly txCommitSchemas: readonly number[];
  /** The current handle's rev, when it has one. */
  readonly rev?: number | undefined;
  /** The subscribed wasm module's `schemaVersion()` (absent from a build without it). */
  readonly wasmSchema?: number | undefined;
  /** The current handle's `writable()` (absent from a build without it). */
  readonly writable?: { readonly ok: true } | { readonly ok: false; readonly error: Failure } | undefined;
  /** Frames drawn: the drawn halves arrive with Task 3 (6F Tasks 9, 13, 16); 0 until then. */
  readonly framesDrawn: number;
}

/** A raw `tx.commit`'s answer: the record, or the coded refusal. */
export type SendReport = { readonly record: CommittedTx } | { readonly error: Failure };

/** `PendingPage`, `PresencePage`: the `pending` and `presence` steps' functions (`client-pending.ts`, `client-presence.ts`, #321). */
export interface ClientPath extends PendingPage, PresencePage {
  /** `protocol`: the versions offered (default the client's whole range). */
  connect(url: string, o?: { protocol?: { min: number; max: number } }): Promise<ConnectReport>;
  /** Creates a project named `name` and opens it; `projectId` opens that one instead. */
  open(name: string, o?: { projectId?: string }): Promise<OpenReport>;
  /** `modules`: the folder (relative to the page, `n-1/`) whose session and wasm modules to run; default this tree's. */
  subscribe(projectId: string, o?: { modules?: string }): Promise<SubscribeReport>;
  commit(ops: readonly unknown[]): Promise<CommitReport>;
  /** `commitGuarded` at `schemaVersion` (the client's own): refused before sending when the copy may not write. */
  commitGuarded(ops: readonly unknown[], schemaVersion: number): Promise<CommitReport>;
  /** A raw `tx.commit` of `ops` at `schemaVersion` against `baseRev` and `generation`. */
  send(tx: { ops: readonly unknown[]; schemaVersion: number; baseRev: number; generation: Generation }): Promise<SendReport>;
  probe(): Promise<ProbeReport>;
  /** Waits for the record at `rev` (another writer's) to be applied (and its patch, unless `patches: false`). */
  follow(rev: number, o?: { patches?: boolean }): Promise<Partial<Seen> & Pick<Seen, "applied">>;
  state(): Promise<StateReport>;
  frames(times: readonly string[]): Promise<FrameReport>;
  /** The frame step's drawn half (`client-frame.ts`): the player on the run's session, a canvas of `size`. */
  mountPlayer(size: { width: number; height: number }): Promise<MountedReport>;
  /** Seeks the mounted player to `t`; what it presented and the canvas read back. */
  drawAt(t: string): Promise<DrawnReport>;
  unmountPlayer(): Promise<void>;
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
  snapshotGets: number;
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
/** `tx.commit` request frames written by any socket of the page. */
let txCommitFrames = 0;
let txCommitSchemas: number[] = [];
let failure: (Failure & { step: string }) | undefined;

/** Counts the `tx.commit` requests among the frames of `data` (one JSON document a line). */
function countFrames(data: unknown): void {
  if (typeof data !== "string") return;
  for (const line of data.split("\n")) {
    if (line.trim() === "") continue;
    try {
      const f = JSON.parse(line) as { _tag?: unknown; tag?: unknown; payload?: { tx?: { schemaVersion?: unknown } } };
      if (f._tag !== "Request" || f.tag !== "tx.commit") continue;
      txCommitFrames++;
      txCommitSchemas.push(Number(f.payload?.tx?.schemaVersion));
    } catch {
      // not a frame of ours
    }
  }
}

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

async function loadWasm(base = "./"): Promise<WasmGlue> {
  const glue = (await import(new URL(`${base}${WASM_GLUE.slice(2)}`, import.meta.url).href)) as WasmGlue;
  await glue.default({ module_or_path: new URL(`${base}wasm/fin_wasm_bg.wasm`, import.meta.url) });
  return glue;
}

/** The session class and wasm glue of `base` (`n-1/`: the pinned previous client's), or this tree's. */
async function modulesOf(base: string | undefined): Promise<{ Preview: typeof PreviewSession; wasm: WasmGlue }> {
  if (base === undefined) return { Preview: PreviewSession, wasm: await loadWasm() };
  const session = (await import(new URL(`${base}session/snapshot.js`, import.meta.url).href)) as { PreviewSession: typeof PreviewSession };
  return { Preview: session.PreviewSession, wasm: await loadWasm(base) };
}

async function connectStep(url: string, o?: { protocol?: { min: number; max: number } }): Promise<ConnectReport> {
  if (run !== undefined) throw new Error("connect runs once");
  const sockets: Run["sockets"] = [];
  // The browser's own WebSocket, each one kept so that `dropSocket` can close the live one, and
  // its `tx.commit` requests counted.
  const Tracked = class extends WebSocket {
    constructor(u: string, protocols: string[]) {
      super(u, protocols);
      sockets.push({ ws: this, offered: [...protocols] });
    }
    override send(data: string): void {
      countFrames(data);
      super.send(data);
    }
  } as unknown as WebSocketConstructor;
  const client = connect({ url, ticket, WebSocket: Tracked, callTimeoutMs: CALL_TIMEOUT_MS, ...(o?.protocol === undefined ? {} : { protocol: o.protocol }) });
  run = { client, sockets, dropped: false, snapshotGets: 0 };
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

async function openStep(name: string, o?: { projectId?: string }): Promise<OpenReport> {
  const { client } = need(run, "connection");
  const made = o?.projectId === undefined ? await client.projectCreate({ name, rate: "30" }) : undefined;
  const opened = await client.projectOpen({ projectId: made?.projectId ?? o!.projectId! });
  // An existing project's report names it as opened.
  const created = made ?? opened;
  const { projects } = await client.projectList({});
  const entry = projects.find((p) => p.projectId === created.projectId);
  need(run, "connection").projectId = opened.projectId;
  return {
    created: { projectId: created.projectId, rev: created.rev },
    opened: { projectId: opened.projectId, rev: opened.rev },
    listed: entry === undefined ? undefined : { projectId: entry.projectId, open: entry.open, dir: entry.dir },
  };
}

async function subscribeStep(projectId: string, o?: { modules?: string }): Promise<SubscribeReport> {
  const r = need(run, "connection");
  if (r.projectId !== projectId) throw new Error(`the page opened ${r.projectId ?? "no project"}, not ${projectId}`);
  const { Preview, wasm } = await modulesOf(o?.modules);
  r.wasm = wasm;
  const rpc = {
    snapshotGet: async (p: Parameters<WireClient["snapshotGet"]>[0]) => {
      r.snapshotGets++;
      const snap = await r.client.snapshotGet(p);
      r.last = snap;
      return snap;
    },
    opsSubscribe: (p: Parameters<WireClient["opsSubscribe"]>[0], signal: AbortSignal) => holdable(r.client.opsSubscribe(p, signal)),
  };
  const session = Preview.start({ rpc, projectId, branch: BRANCH, fromSnapshot: (json, rev, generation) => wasm.Session.fromSnapshot(json, rev, generation) });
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

async function guardedStep(ops: readonly unknown[], schemaVersion: number): Promise<CommitReport> {
  const r = need(run, "connection");
  const session = need(r.session, "session") as PreviewSession<WasmSession & WritableHandle>;
  const tx = { txId: crypto.randomUUID(), author: "client-path", branch: BRANCH, baseRev: session.current().rev, schemaVersion, ops };
  const record: CommittedTx = await commitGuarded(session, r.client, { projectId: need(r.projectId, "project"), tx: tx as never });
  const s = (await seen(record.rev, false)) as Seen;
  const floor = (record as { minSchemaVersion?: number }).minSchemaVersion;
  return { rev: record.rev, bindings: { ...record.bindings }, schemaVersion: record.tx.schemaVersion, minSchemaVersion: floor, ...s };
}

const failureOf = (e: unknown): Failure => {
  const c = e as { code?: unknown; message?: unknown; details?: unknown } | null;
  if (typeof c?.code === "string") return { code: c.code, message: String(c.message ?? ""), details: c.details };
  return { code: "", message: describe(e) };
};

async function sendStep(o: { ops: readonly unknown[]; schemaVersion: number; baseRev: number; generation: Generation }): Promise<SendReport> {
  const r = need(run, "connection");
  const tx = { txId: crypto.randomUUID(), author: "client-path", branch: BRANCH, baseRev: o.baseRev, schemaVersion: o.schemaVersion, ops: o.ops };
  try {
    return { record: await r.client.txCommit({ projectId: need(r.projectId, "project"), tx: tx as never, generation: o.generation }) };
  } catch (e) {
    return { error: failureOf(e) };
  }
}

async function probeStep(): Promise<ProbeReport> {
  const r = run;
  const count = (type: SessionEvent["type"]) => events.filter((e) => e.type === type).length;
  const final = events.findLast((e) => e.type === "error");
  let handle: WasmSession | undefined;
  try {
    handle = r?.session?.current();
  } catch {
    handle = undefined;
  }
  let writable: ProbeReport["writable"];
  if (typeof handle?.writable === "function") {
    try {
      handle.writable();
      writable = { ok: true };
    } catch (e) {
      writable = { ok: false, error: failureOf(e) };
    }
  }
  return {
    events: { snapshot: count("snapshot"), applied: count("applied"), error: count("error") },
    last: events.at(-1),
    error: final?.type === "error" ? failureOf(final.error) : undefined,
    failure,
    snapshotGets: r?.snapshotGets ?? 0,
    txCommitFrames,
    txCommitSchemas: [...txCommitSchemas],
    rev: handle?.rev,
    wasmSchema: typeof r?.wasm?.schemaVersion === "function" ? r.wasm.schemaVersion() : undefined,
    writable,
    framesDrawn: 0,
  };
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

async function mountStep(size: { width: number; height: number }): Promise<MountedReport> {
  const r = need(run, "connection");
  const session = need(r.session, "session");
  const projectId = need(r.projectId, "project");
  // The project as it is now (the clip the run added since its subscribe snapshot), for the feeder's routing.
  const project = (await r.client.snapshotGet({ projectId, branch: BRANCH })).project as Project;
  return mountOnRun({ rpc: r.client, session, projectId, branch: BRANCH, timeline: need(r.timeline, "timeline"), project: () => project }, size);
}

async function closeStep(): Promise<CloseReport> {
  const r = need(run, "connection");
  await unmount();
  pendingClose();
  await presenceClose();
  await r.session?.close();
  r.patchAbort?.abort();
  await r.patchLoop;
  const { skipped } = r.client.stats();
  r.client.close();
  run = undefined;
  const out = { errors: errorsNow(), skipped };
  // The next connection starts a new run: its events and errors are its own.
  events.length = 0;
  patches.length = 0;
  errors.length = 0;
  txCommitFrames = 0;
  txCommitSchemas = [];
  failure = undefined;
  return out;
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
        failure = { step: name, ...failureOf(e) };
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
  commitGuarded: guardedStep,
  send: sendStep,
  probe: probeStep,
  follow: (rev: number, o?: { patches?: boolean }) => seen(rev, o?.patches !== false),
  state: stateStep,
  frames: framesStep,
  mountPlayer: mountStep,
  drawAt,
  unmountPlayer: unmount,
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
  ...pendingPage(() => run),
  ...presencePage(() => run),
} satisfies ClientPath);
