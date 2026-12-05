// The job loop of a plugin process (plan 8B Decisions 2, 7, 21): `hello` (`v` 1, `minor` 0,
// family `plugin`, `plugin: {protocol: "1.0"}`, no `envelope` hash; arch D46), then one job at
// a time. The handles' roots are read from the environment once, before `hello` (`roots.ts`). A `plugin.command` v1
// job's params are a `CommandRun` and its `extra` the `PluginContext`; the handler's
// `{tx}`/`{data}` becomes the `CommandOut` result. A plugin with `hooks` also announces
// `plugin.hook` v1 (7F Decision 20): its params are a `HookRun`, the handler named by
// `handler` answers the `HookReply` result (`allow`, `block {reason}`, `context {text}`; no
// `modify`, spec §9.1). A plugin with `analyzers` also announces `plugin.analyze` v1 (8C Task
// 26, `analyzer-io.ts`): its params are an `AnalyzeRun`, the analyzer it names answers the
// `AnalyzeResult`; a plugin with `fileCommands` announces `plugin.file` v1 (8L Task 3,
// `file-command-io.ts`): its params are a `FileRun`, the command it names answers the
// `FileResult` of its direction, checked before it is sent; a plugin with `surfaces` announces
// `plugin.ui` v1 (8K Task 8, `surface.ts`): its params are a `UiRender`, the handler named by its
// surface answers the state document, sent as `{state}`. Any job may send `progress` (`host.progress`). After each job a process started with a
// trailing `--warm` sends `ready`; any other exits. `alive` goes out every `ALIVE_MS` from
// `hello`, and every `limits.aliveMs` of the latest `start` from then on (as fin-jobs' worker).
// `cancel` aborts the job's signal and fails its pending calls; the job ends `JOB_CANCELLED`
// when the handler settles, or after `CANCEL_GRACE_MS` with the process exiting (a handler that
// ignores its signal is not trusted to stop). `shutdown` ends the process with 0, stdin EOF
// with 70 (the host is gone). An unknown host message type is dropped (a newer host's; never
// fatal).
//
// Every job is answered: a result that does not serialise (a BigInt, a cycle) is
// `PLUGIN_PROTOCOL {reason: badResult}`, one over the line cap `{reason: tooLarge, bytes}`; an
// error line that does not fit (or serialise) is sent again with its message cut to 1 KiB and
// no details, and failing that as a fixed `PLUGIN_PROTOCOL {reason: tooLarge, bytes}`.
import type { AnalyzeResult, CommandOut, CommandRun, FileResult, FileTx, HookReply, HookRun, HostMethod, JobError, Op, PluginContext, PluginHookRequest as HookRequest, PluginStart, UiRenderOut, WorkerMsg } from "@finisher/core-types";
import { ANALYZE_KIND, ANALYZE_KIND_VERSION, type AnalyzerCall, decodeAnalyzeRun, toAnalyzeOut, unknownAnalyzer } from "./analyzer-io.ts";
import { decodeFileRun, FILE_KIND, FILE_KIND_VERSION, type FileCall, toFileOut, unknownFileCommand } from "./file-command-io.ts";
import { EXIT_HOST_GONE, Envelope, type EnvelopeIo, type Incoming, LineTooLong } from "./envelope.ts";
import { cancelledError, codes, fromJobError, type PluginError, protocolError, toPluginError } from "./errors.ts";
import { MODEL_FLOOR, MODEL_SCHEMA } from "./generated/model.ts";
import { Host, type ProgressReport } from "./host.ts";
import { decodeUiRender, type SurfaceHandler, UI_KIND, UI_KIND_VERSION, unknownSurface } from "./surface.ts";
import { JobFiles, PLUGIN_PROTOCOL, PLUGIN_WIRE_MINOR, PLUGIN_WIRE_V, readRoots } from "./roots.ts";
// Types only: the bundle carries no core-types (`MODEL_SCHEMA` below).
import type { SCHEMA_VERSION } from "@finisher/core-types";

/** The job kind of a command run and its version (`fin_plugin_api::protocol::COMMAND_KIND`). */
export const COMMAND_KIND = "plugin.command";
export const COMMAND_KIND_VERSION = 1;
/** The job kind of a hook handler's run and its version (`fin_plugin_api::protocol::HOOK_KIND`). */
export const HOOK_KIND = "plugin.hook";
export const HOOK_KIND_VERSION = 1;
/** How long a cancelled handler may take to settle before the process gives up on it. */
export const CANCEL_GRACE_MS = 1500;
/** The `alive` interval from `hello` until the first `start` sets its own (fin-jobs' default). */
export const ALIVE_MS = 5000;
/** The longest message an error is cut to when its line does not fit. */
const SHORT_MESSAGE_BYTES = 1024;

/** What a command handler returns: ops to commit (`writes: true` commands) or data. */
export type CommandResult = { readonly tx: Op[] } | { readonly data: unknown } | undefined | void;

/** A command handler: `args` are already checked against the manifest's schema by the host. */
export type CommandHandler = (args: any, host: Host) => CommandResult | Promise<CommandResult>;

/** What a hook handler returns: a `HookReply`, or nothing for `allow`. */
export type HookResult = HookReply | undefined | void;

/** A hook handler: `req` is the event's request (the project by id, no folder: #439); `block` refuses a blocking event's action. */
export type HookHandler = (req: HookRequest, host: Host) => HookResult | Promise<HookResult>;

/** An analyzer: the run the host built, and the job's host (`mediaPcm`, `readWhole`, `progress`, `writeOutput`). */
export type AnalyzerHandler = (call: AnalyzerCall, host: Host) => AnalyzeResult | Promise<AnalyzeResult>;

/** A file command: the run the host built, and the job's host (`readInput` and `writeOutput` through the call, `project.snapshot`, `net.fetch`); it answers the `FileResult` of its run's direction. */
export type FileCommandHandler = (call: FileCall, host: Host) => FileResult | Promise<FileResult>;

export interface PluginDefinition {
  /** Handlers by the command's name in the manifest. */
  readonly commands?: { readonly [name: string]: CommandHandler };
  /** Hook handlers by the manifest's `contributes.hooks[].handler` name (one may serve several events). */
  readonly hooks?: { readonly [handler: string]: HookHandler };
  /** Analyzers by the manifest's `contributes.analyzers[].id`. */
  readonly analyzers?: { readonly [id: string]: AnalyzerHandler };
  /** File commands by the manifest's `contributes.fileCommands[].name`. */
  readonly fileCommands?: { readonly [name: string]: FileCommandHandler };
  /** Surface handlers by the manifest's `contributes.ui` status item or pane `id` (those with a `state`). */
  readonly surfaces?: { readonly [id: string]: SurfaceHandler };
}

/** The job's outcome value: each kind's result. */
type Outcome = CommandOut | HookReply | AnalyzeResult | FileResult | UiRenderOut;

// `MODEL_SCHEMA` (core-types' `SCHEMA_VERSION`) and `MODEL_FLOOR` (its floor, #720) are generated
// with core-types (`generated/model.ts`): the SDK bundles without core-types at run time. Every
// transaction a command returns is stamped with `MODEL_SCHEMA` (audit PLUG-1), and with
// `MODEL_FLOOR` for a host that announces it reads it (owner ruling option 1, below).
export { MODEL_FLOOR, MODEL_SCHEMA };

/**
 * The host feature (`fin-plugin-api` `features::TX_FLOOR`, #720) saying the host reads a `tx`
 * result's `minSchemaVersion`. A host built before it refuses the key (its `CommandOut` denies
 * unknown fields), so the floor goes only to a host announcing this.
 */
export const TX_FLOOR_FEATURE = "wire:tx.minSchemaVersion";

/**
 * The `CommandOut` a handler's return value is sent as. `host`: the job's host, asked whether it
 * reads the floor (`TX_FLOOR_FEATURE`); without it, the form every host reads.
 */
export function toCommandOut(r: CommandResult, host?: { hasFeature(id: string): boolean }): CommandOut {
  if (r === undefined || r === null) return { kind: "data", value: null };
  // The ops are in this SDK's model schema; the host reads older ones only where each step up
  // is an identity (PLUG-1).
  // With the floor, a host one step behind that meets it reads them strictly (#720).
  if (typeof r === "object" && "tx" in r && Array.isArray(r.tx)) {
    const floor = MODEL_FLOOR !== undefined && host?.hasFeature(TX_FLOOR_FEATURE) === true ? MODEL_FLOOR : undefined;
    return floor === undefined ? { kind: "tx", ops: r.tx, schemaVersion: MODEL_SCHEMA } : { kind: "tx", ops: r.tx, schemaVersion: MODEL_SCHEMA, minSchemaVersion: floor };
  }
  if (typeof r === "object" && "data" in r) return { kind: "data", value: r.data ?? null };
  throw protocolError("a command returned neither {tx} nor {data}", { reason: "badResult" });
}

// `MODEL_SCHEMA` is core-types' `SCHEMA_VERSION`, both literal types: a model bump that leaves it
// behind fails the typecheck (#683; at 8 the host refused this SDK's schema-10 `asset.add`).
MODEL_SCHEMA satisfies typeof SCHEMA_VERSION;

const badReply = (): PluginError => protocolError("a hook answered neither allow, block nor context (a reply is {reply: allow | block | context} with no other field)", { reason: "badReply" });

/**
 * The `HookReply` a hook handler's return value is sent as: `undefined` is `allow`; anything but
 * exactly `{reply: "allow"}`, `{reply: "block", reason}` or `{reply: "context", text}` (a
 * `modify`, an unknown field, a non-string, `null`) is `PLUGIN_PROTOCOL {reason: badReply}`, as the
 * host's strict decoder would refuse it.
 */
export function toHookOut(r: HookResult): HookReply {
  if (r === undefined) return { reply: "allow" };
  // `null` (an untyped handler's) is no reply: failing it keeps a `PreMerge` closed (Decision 3).
  if (typeof r !== "object" || r === null || Array.isArray(r)) throw badReply();
  const keys = Object.keys(r).sort().join(",");
  const o = r as Record<string, unknown>;
  if (o["reply"] === "allow" && keys === "reply") return { reply: "allow" };
  if (o["reply"] === "block" && keys === "reason,reply" && typeof o["reason"] === "string") return { reply: "block", reason: o["reason"] };
  if (o["reply"] === "context" && keys === "reply,text" && typeof o["text"] === "string") return { reply: "context", text: o["text"] };
  throw badReply();
}

interface Running {
  readonly id: string;
  readonly abort: AbortController;
  readonly calls: Set<number>;
  /** The host cancelled it: it ends `JOB_CANCELLED` whatever the handler does. */
  cancelled: boolean;
  ended: boolean;
  /** The cancel's grace timer, cleared when the job ends first. */
  grace?: ReturnType<typeof setTimeout>;
}

interface Pending {
  readonly job: Running;
  readonly resolve: (v: unknown) => void;
  readonly reject: (e: PluginError) => void;
}

/**
 * Runs `def` over `io` (the process's stdio unless a test passes its own); `argv` decides
 * `--warm`; `env` holds the handles' roots (`FIN_PLUGIN_ROOT_*`, read once here).
 */
export function runPlugin(def: PluginDefinition, io: EnvelopeIo, argv: ReadonlyArray<string>, env: Readonly<Record<string, string | undefined>> = process.env): void {
  const warm = argv.at(-1) === "--warm";
  const roots = readRoots(env);
  const commands = def.commands ?? {};
  const hooks = def.hooks ?? {};
  const analyzers = def.analyzers ?? {};
  const fileCommands = def.fileCommands ?? {};
  const surfaces = def.surfaces ?? {};
  const kinds = [{ kind: COMMAND_KIND, version: COMMAND_KIND_VERSION }];
  const hasHooks = Object.keys(hooks).length > 0;
  const hasAnalyzers = Object.keys(analyzers).length > 0;
  if (hasHooks) kinds.push({ kind: HOOK_KIND, version: HOOK_KIND_VERSION });
  const hasFileCommands = Object.keys(fileCommands).length > 0;
  if (hasAnalyzers) kinds.push({ kind: ANALYZE_KIND, version: ANALYZE_KIND_VERSION });
  if (hasFileCommands) kinds.push({ kind: FILE_KIND, version: FILE_KIND_VERSION });
  const hasSurfaces = Object.keys(surfaces).length > 0;
  if (hasSurfaces) kinds.push({ kind: UI_KIND, version: UI_KIND_VERSION });
  const pending = new Map<number, Pending>();
  let nextCall = 0;
  let job: Running | undefined;
  let alive: ReturnType<typeof setInterval> | undefined;

  const envelope = new Envelope(io, onMessage, () => stop(EXIT_HOST_GONE));
  envelope.send({ t: "hello", v: PLUGIN_WIRE_V, minor: PLUGIN_WIRE_MINOR, role: "worker", family: "plugin", kinds, warm, pid: process.pid, plugin: { protocol: PLUGIN_PROTOCOL } });
  setAlive(ALIVE_MS);

  function setAlive(ms: number): void {
    if (alive !== undefined) clearInterval(alive);
    alive = setInterval(() => trySend({ t: "alive" }), ms);
    alive.unref();
  }

  function stop(code: number): void {
    if (alive !== undefined) clearInterval(alive);
    if (job !== undefined) end(job);
    envelope.close(code);
  }

  function end(j: Running): void {
    j.ended = true;
    if (j.grace !== undefined) clearTimeout(j.grace);
    if (!j.abort.signal.aborted) j.abort.abort(cancelledError());
    for (const id of j.calls) {
      pending.get(id)?.reject(cancelledError());
      pending.delete(id);
    }
    j.calls.clear();
  }

  /** Sends `msg`; what stops it (`LineTooLong`, JSON's TypeError on a BigInt or a cycle) is returned, never thrown. */
  function trySend(msg: WorkerMsg): { readonly failure: unknown } | undefined {
    try {
      envelope.send(msg);
      return undefined;
    } catch (failure) {
      return { failure };
    }
  }

  const tooLarge = (bytes: number): JobError =>
    protocolError("the command's outcome is too large for one envelope line", { reason: "tooLarge", bytes }).toJobError();

  /** Sends a job's result; one that does not serialise is `badResult`, one past the cap `tooLarge`. */
  function sendResult(id: string, value: Outcome): void {
    const sent = trySend({ t: "result", job: id, value });
    if (sent === undefined) return;
    if (sent.failure instanceof LineTooLong) return sendError(id, tooLarge(sent.failure.bytes));
    sendError(id, protocolError("the command's result cannot be serialised as JSON", { reason: "badResult" }).toJobError());
  }

  /** Sends a job's error; failing that, its code and a message cut to 1 KiB; failing that, `tooLarge`. */
  function sendError(id: string, error: JobError): void {
    const first = trySend({ t: "error", job: id, error });
    if (first === undefined) return;
    const code = typeof error.code === "string" ? error.code : codes.PLUGIN_COMMAND_FAILED;
    const second = trySend({ t: "error", job: id, error: { code, message: cut(String(error.message), SHORT_MESSAGE_BYTES) } });
    if (second === undefined) return;
    const bytes = first.failure instanceof LineTooLong ? first.failure.bytes : second.failure instanceof LineTooLong ? second.failure.bytes : 0;
    trySend({ t: "error", job: id, error: tooLarge(bytes) });
  }

  function call(j: Running, method: HostMethod, params: unknown): Promise<unknown> {
    if (j.ended || j.abort.signal.aborted) return Promise.reject(cancelledError());
    const id = ++nextCall;
    return new Promise((resolve, reject) => {
      const sent = trySend({ t: "call", id, method, params });
      if (sent !== undefined) {
        const e = sent.failure;
        if (e instanceof LineTooLong) return reject(protocolError("a host call is too large for one envelope line", { reason: "tooLarge", method, bytes: e.bytes }));
        return reject(toPluginError(e));
      }
      pending.set(id, { job: j, resolve, reject });
      j.calls.add(id);
    });
  }

  /** `j`'s progress line, sent at once by the caller (never queued behind the job); none once it is cancelled or has ended. */
  function report(j: Running, p: ProgressReport): void {
    if (j.ended || j.cancelled) return;
    trySend({ t: "progress", job: j.id, ...p });
  }

  /** The job's host. */
  const hostOf = (j: Running, ctx: PluginContext, run: CommandRun | undefined, start: PluginStart, rev?: number): Host =>
    new Host(ctx, run, j.abort.signal, (m, p) => call(j, m, p), new JobFiles(roots, ctx.handles, start.files), (p) => report(j, p), rev);

  /** Ends `j` with `outcome` (a cancelled job always as `JOB_CANCELLED`); `ready` or exit next. */
  function finish(j: Running, outcome: { readonly error: JobError } | { readonly value: Outcome }, exit = !warm): void {
    if (j.ended) return;
    end(j);
    job = undefined;
    if (j.cancelled) sendError(j.id, cancelledError().toJobError());
    else if ("error" in outcome) sendError(j.id, outcome.error);
    else sendResult(j.id, outcome.value);
    if (exit) stop(0);
    else trySend({ t: "ready" });
  }

  async function serve(j: Running, start: PluginStart): Promise<void> {
    const sj = start.job;
    const isHook = hasHooks && sj.kind === HOOK_KIND && sj.kindVersion === HOOK_KIND_VERSION;
    const isAnalyze = hasAnalyzers && sj.kind === ANALYZE_KIND && sj.kindVersion === ANALYZE_KIND_VERSION;
    const isFile = hasFileCommands && sj.kind === FILE_KIND && sj.kindVersion === FILE_KIND_VERSION;
    const isSurface = hasSurfaces && sj.kind === UI_KIND && sj.kindVersion === UI_KIND_VERSION;
    if (!isHook && !isAnalyze && !isFile && !isSurface && (sj.kind !== COMMAND_KIND || sj.kindVersion !== COMMAND_KIND_VERSION)) {
      const serves = kinds.map((k) => `${k.kind} v${k.version}`).join(" and ");
      throw protocolError(`this plugin serves ${serves} only`, { reason: "kind", kind: sj.kind, version: sj.kindVersion });
    }
    if (isHook) return serveHook(j, sj.params as HookRun | null, sj.extra, start);
    if (isAnalyze) return serveAnalyze(j, sj.params, sj.extra, start);
    if (isFile) return serveFile(j, sj.params, sj.extra, start);
    if (isSurface) return serveSurface(j, sj.params, sj.extra, start);
    const run = sj.params as CommandRun;
    if (typeof run !== "object" || run === null || typeof run.command !== "string" || typeof run.rev !== "number") {
      throw protocolError("a command job's params are not a command run", { reason: "params" });
    }
    const ctx = contextOf(sj.extra);
    const handler = Object.hasOwn(commands, run.command) ? commands[run.command] : undefined;
    if (handler === undefined) throw protocolError(`this plugin has no command ${JSON.stringify(run.command)}`, { reason: "unknownCommand", command: run.command });
    const host = hostOf(j, ctx, run, start);
    return void finish(j, { value: toCommandOut(await handler(run.args, host), host) });
  }

  async function serveHook(j: Running, run: HookRun | null, extra: unknown, start: PluginStart): Promise<void> {
    const req = typeof run === "object" && run !== null ? run.request : undefined;
    if (run === null || typeof req !== "object" || req === null || typeof run.handler !== "string" || typeof req.event !== "string" || typeof req.v !== "number") {
      throw protocolError("a hook job's params are not a hook run", { reason: "params" });
    }
    const ctx = contextOf(extra);
    const handler = Object.hasOwn(hooks, run.handler) ? hooks[run.handler] : undefined;
    if (handler === undefined) throw protocolError(`this plugin has no hook handler ${JSON.stringify(run.handler)}`, { reason: "unknownHook", handler: run.handler });
    const host = hostOf(j, ctx, undefined, start);
    // The project by id only, whatever the host sent: an older host's `project.dir` never
    // reaches a handler (#439).
    const { project, ...rest } = req as HookRequest & { project?: { id?: unknown } | null };
    const own: HookRequest = { ...rest, ...(project === undefined || project === null ? {} : { project: { id: String(project.id) } }) };
    return void finish(j, { value: toHookOut(await handler(own, host)) });
  }

  async function serveAnalyze(j: Running, params: unknown, extra: unknown, start: PluginStart): Promise<void> {
    const c = decodeAnalyzeRun(params);
    const ctx = contextOf(extra);
    const handler = Object.hasOwn(analyzers, c.analyzer) ? analyzers[c.analyzer] : undefined;
    if (handler === undefined) throw unknownAnalyzer(c.analyzer);
    return void finish(j, { value: toAnalyzeOut(await handler(c, hostOf(j, ctx, undefined, start))) });
  }

  async function serveFile(j: Running, params: unknown, extra: unknown, start: PluginStart): Promise<void> {
    const c = decodeFileRun(params);
    const ctx = contextOf(extra);
    const handler = Object.hasOwn(fileCommands, c.command) ? fileCommands[c.command] : undefined;
    if (handler === undefined) throw unknownFileCommand(c.command);
    // The snapshot held at submit: its pages are of that rev.
    const host = hostOf(j, ctx, undefined, start, c.run.snapshot?.rev);
    return void finish(j, { value: toFileOut(await handler(c, host), c.run, (tx) => stampTx(tx, host)) });
  }

  async function serveSurface(j: Running, params: unknown, extra: unknown, start: PluginStart): Promise<void> {
    const c = decodeUiRender(params);
    const ctx = contextOf(extra);
    const handler = Object.hasOwn(surfaces, c.surface) ? surfaces[c.surface] : undefined;
    if (handler === undefined) throw unknownSurface(c.surface);
    return void finish(j, { value: { state: (await handler(c, hostOf(j, ctx, undefined, start))) ?? null } });
  }

  function onStart(start: PluginStart): void {
    if (job !== undefined) {
      sendError(start.job.id, protocolError("a job started while another runs", { reason: "busy" }).toJobError());
      return;
    }
    const aliveMs = start.limits.aliveMs;
    if (aliveMs > 0) setAlive(aliveMs);
    const j: Running = { id: start.job.id, abort: new AbortController(), calls: new Set(), cancelled: false, ended: false };
    job = j;
    serve(j, start).catch((e: unknown) => finish(j, { error: jobErrorOf(e) }));
  }

  function onCancel(id: string): void {
    const j = job;
    if (j === undefined || j.id !== id || j.cancelled) return;
    j.cancelled = true;
    j.abort.abort(cancelledError());
    for (const cid of j.calls) {
      pending.get(cid)?.reject(cancelledError());
      pending.delete(cid);
    }
    j.calls.clear();
    // A handler that does not settle in time is abandoned with its process.
    j.grace = setTimeout(() => finish(j, { error: cancelledError().toJobError() }, true), CANCEL_GRACE_MS);
    j.grace.unref();
  }

  function onMessage(m: Incoming): void {
    switch (m.t) {
      case "start":
        return onStart(m);
      case "cancel":
        return onCancel(m.job);
      case "reply": {
        const p = pending.get(m.id);
        if (p === undefined) return;
        pending.delete(m.id);
        p.job.calls.delete(m.id);
        if (m.error !== undefined) p.reject(fromJobError(m.error));
        else p.resolve(m.value);
        return;
      }
      case "shutdown":
        return stop(0);
      // An unknown type is a newer host's, dropped (Decision 21).
      default:
        return;
    }
  }
}

/** An import's transaction stamped as a command's is: this SDK's model schema when it names none, its floor only for a host that reads one. */
function stampTx(tx: FileTx, host: Host): FileTx {
  const schemaVersion = tx.schemaVersion ?? MODEL_SCHEMA;
  const minSchemaVersion = host.hasFeature(TX_FLOOR_FEATURE) ? (tx.minSchemaVersion ?? (schemaVersion === MODEL_SCHEMA ? MODEL_FLOOR : undefined)) : undefined;
  const { minSchemaVersion: _dropped, ...rest } = tx;
  return { ...rest, schemaVersion, ...(minSchemaVersion === undefined ? {} : { minSchemaVersion }) };
}

/** The job's `extra` as a plugin context; `PLUGIN_PROTOCOL {reason: context}` otherwise. */
function contextOf(extra: unknown): PluginContext {
  const ctx = extra as PluginContext | undefined;
  if (typeof ctx !== "object" || ctx === null || typeof ctx.limits !== "object" || ctx.limits === null) {
    throw protocolError("a job carries no plugin context", { reason: "context" });
  }
  return ctx;
}

/** A thrown value as a `JobError`, even when reading it throws (a hostile getter). */
function jobErrorOf(e: unknown): JobError {
  try {
    return toPluginError(e).toJobError();
  } catch {
    return { code: codes.PLUGIN_COMMAND_FAILED, message: "the command failed" };
  }
}

/** `s` cut to at most `max` UTF-8 bytes, on a code point boundary. */
function cut(s: string, max: number): string {
  if (Buffer.byteLength(s) <= max) return s;
  let bytes = 0;
  let out = "";
  for (const ch of s) {
    bytes += Buffer.byteLength(ch);
    if (bytes > max) break;
    out += ch;
  }
  return out;
}

/**
 * Starts the plugin on this process's stdin and stdout. Call it once, at the top level of the
 * entry module: `definePlugin({ commands: { "trim-silence": async (args, host) => ({ tx }) } })`,
 * with hook handlers `hooks: { guard: (req, host) => ({ reply: "block", reason }) }`.
 */
export function definePlugin(def: PluginDefinition): PluginDefinition {
  runPlugin(
    def,
    {
      input: process.stdin,
      output: process.stdout,
      exit: (code) => process.exit(code),
      warn: (line) => process.stderr.write(`${line}\n`),
    },
    process.argv.slice(2),
  );
  return def;
}


/** Starts a plugin of surfaces by the manifest's status item or pane `id` (`definePlugin({surfaces})`, `surface.ts`). */
export function defineSurface(surfaces: { readonly [id: string]: SurfaceHandler }): PluginDefinition {
  return definePlugin({ surfaces });
}
