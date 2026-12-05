// The host API 1.1 a plugin process reaches through `call {id, method, params}` (sp8b plan
// Task 7; spec §3.6; the `plugin` family's `onCall`). Every call, in order:
// 1. names a method this host serves (a reserved or not yet served one is `INVALID_REQUEST
//    {method, feature: "call:<method>", reason: featureMissing}`, arch D39; any other name
//    `INVALID_REQUEST {method, reason: unknownMethod}`) and
//    decodes its params with the `fin-plugin-api` type the generated schema comes from
//    (`PLUGIN_PROTOCOL {method, error}` otherwise; the process is not killed);
// 2. runs under its own job's authority (spec §3.3, Decision 28): the key comes from the job
//    the call belongs to, never from the request; a process whose key is no longer the job's
//    (its class's policy generation moved on) is answered `PLUGIN_AUTHORITY_RETIRED`, which
//    a caller retries under the new key;
// 3. narrows the job's rights by the live invoker (`narrowRights`: revoked → `CREDENTIAL_REVOKED`)
//    and checks the method's permission and reach (`authorizeMethod`, Task 6) against the
//    job's project and branch;
// 4. then acts: `project.snapshot` pages the project's canonical JSON as a plugin reads it
//    (absolute asset paths become file names, #439; `PAGE_BYTES` a page before base64) from one snapshot pinned for the job, so every page and view of one job
//    has the same `rev`: a command's is the snapshot `commands.ts` read at submit (`hold`),
//    whose rev is its `CommandRun.rev` and its transaction's `baseRev` (Task 9); a file
//    command's is the hold its nested `FileRun.snapshot {branch, rev, held}` names, and none
//    once that hold is gone (8L Task 4); any other job's is the head at its first read
//    (fin-node reads a branch at its head only);
//    `project.view` renders `fin view`'s screenplay of the same snapshot, capped at
//    `VIEW_BYTES`; `log` goes to the server log (`log.ts`); `net.fetch` and `net.read` go to
//    the egress broker (`egress.ts`, Task 8) with the job's approved `net` origins;
//    `media.pcm`, `analysis.get|find` go to `calls-analysis.ts` and `job.submit` to
//    `job-submit.ts` (8C Task 16), with the narrowed rights; `ui.state.set`, `ui.notify` and
//    `ui.reveal` to the UI service (`plugins/ui/host-calls.ts`, 8K Task 9), a state with where
//    the job read (`snapshotAt`: its pinned or held snapshot; none, unknown: 8K Task 10).
// Every call of a plugin job, answered or refused, is counted for `plugin.stats` (`stats.ts`,
// Task 15) while the journal records: its method family, time, error code and bytes.
import { randomBytes } from "node:crypto";
import { FinError, type JobView } from "@finisher/contracts";
import type { JobRights, JobSubmit, NetFetch, NetRead } from "@finisher/core-types";
import { decodePluginCall, pluginProjectView, pluginRedactProject } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, finErrorRaw, toFinError } from "../../errors.ts";
import { scrubbedMessage } from "../scrub.ts";
import { type CallCtx, type OnCall, projectOfJob } from "../../jobs/kinds.ts";
import { bareKey } from "./keys.ts";
import type { Egress } from "./egress.ts";
import { hostRoots, type PluginLog } from "./log.ts";
import type { PluginStatsRecorder } from "./stats.ts";
import { authorizeMethod, type ReachDeps } from "./reach.ts";
import { type LiveInvoker, narrowRights, PENDING_METHODS, type ServedMethod } from "./rights.ts";
import { type AnalysisCall, type AnalysisCallDeps, makeAnalysisCalls } from "./calls-analysis.ts";
import { type JobSubmitDeps, makeJobSubmits } from "./job-submit.ts";
import type { UiHostCalls } from "../ui/host-calls.ts";

/** A snapshot page's bytes before base64: its base64 and the envelope fit 5C's 1 MiB line. */
export const PAGE_BYTES = 768_000;
/** The largest `project.view` text, as JSON-encoded bytes. */
export const VIEW_BYTES = 768 * 1024;

/** What the calls read, bound once the server's pieces exist (`PluginHost.serve`). */
export interface CallDeps {
  readonly live: LiveInvoker;
  readonly reach: ReachDeps;
  /** The project's branch now: `{rev, project}` (the registry's `snapshot`). */
  readonly snapshot: (projectId: string, branch: string) => Effect.Effect<{ readonly rev: number; readonly project: unknown }, FinError>;
  /** The analysis calls' sources (8C Task 16); without them those calls are `PLUGIN_RUNTIME_UNAVAILABLE`. */
  readonly analysis?: AnalysisCallDeps;
  /** `job.submit`'s engine and manifests (8C Task 16). */
  readonly jobs?: JobSubmitDeps;
}

export interface HostCallsDeps {
  /** The bound deps; `undefined` until the server serves calls (`PLUGIN_RUNTIME_UNAVAILABLE`). */
  readonly deps: () => CallDeps | undefined;
  /** The key `job` runs under now (`PluginHost.warmKeyOf`). */
  readonly keyNow: (job: JobView) => string;
  /** The key a cold process of `jobId` was started under. */
  readonly coldKey: (jobId: string) => string | undefined;
  readonly log: PluginLog;
  /** The egress broker (`net.fetch`, `net.read`). */
  readonly egress: Egress;
  /** `plugin.stats`' counters (Task 15). */
  readonly stats?: PluginStatsRecorder;
  /** The known roots of a project's text (`PluginHost.rootsOf`, #697); `hostRoots()` without it. */
  readonly rootsOf?: (projectId: string) => readonly string[];
  /** The UI host calls (8K Task 9, set by the UI service); without them those calls are `PLUGIN_RUNTIME_UNAVAILABLE`. */
  readonly ui?: () => UiHostCalls | undefined;
}

/**
 * A snapshot a job reads: its rev, its history generation, the project's canonical JSON
 * (`json`, what a command's transaction applies to) and the same project as a plugin reads it
 * (`seen`, absolute asset paths and the paths inside text redacted to file names, #439, #545),
 * whose bytes `project.snapshot` pages and against which a command's written-back text is
 * restored.
 */
export interface Pinned {
  readonly rev: number;
  readonly generation?: unknown;
  readonly json: string;
  readonly seen: string;
  readonly bytes: Buffer;
}

/** `project`'s branch at `rev` as `pinned()` keeps it. */
export function pinOf(s: { readonly rev: number; readonly project: unknown; readonly generation?: unknown }, roots: readonly string[] = hostRoots()): Pinned {
  const json = JSON.stringify(s.project);
  // Text positions lose the host's folders and the server's roots too (#545, #697, as a hook payload's).
  const seen = pluginRedactProject(json, roots);
  return { rev: s.rev, ...(s.generation === undefined ? {} : { generation: s.generation }), json, seen, bytes: Buffer.from(seen, "utf8") };
}

/** A `plugin.file` job's snapshot (`FileRun.snapshot`, 8L Task 4): nested, unlike a command's. */
function fileSnapshotOf(job: JobView): { readonly held?: unknown; readonly rev?: unknown; readonly branch?: unknown } | undefined {
  const s = (job.params as { snapshot?: unknown } | null)?.snapshot;
  return s !== null && typeof s === "object" ? (s as Record<string, unknown>) : undefined;
}

/**
 * A job's held snapshot handle, when its params name one: a command's `CommandRun.snapshot`,
 * a file command's `FileRun.snapshot.held`. A file job's hold is binding (`strict`): its pages
 * are that hold's or none, never the live branch's.
 */
function heldOfJob(job: JobView): { readonly id: string; readonly strict: boolean } | undefined {
  const s = (job.params as { snapshot?: unknown } | null)?.snapshot;
  if (typeof s === "string") return { id: s, strict: false };
  const held = fileSnapshotOf(job)?.held;
  return typeof held === "string" ? { id: held, strict: true } : undefined;
}

/** Keys of a store or registry error a plugin may see: ids, literals and flags. */
const OPAQUE_KEYS = ["projectId", "branch", "branchId", "rev", "reason", "retryable", "operation", "sinceMs"];
/** A string a plugin may see in such an error: an id or a literal (`engineBusy`), never free text. */
const LITERAL = /^[A-Za-z0-9_.#@-]{1,128}$/;

/**
 * A store or registry read's refusal as a plugin sees it (#439): its code, fixed words and the
 * details that are ids, literals or flags. Those errors are not this module's words and can name
 * a project's folder (`PROJECT_NOT_FOUND {dir}`, "no finisher.project.json in …", a migration's
 * decode error under `reason`), which no pattern can find in every spelling.
 */
export function opaque(e: FinError): FinError {
  const d = e.details !== null && typeof e.details === "object" ? (e.details as Record<string, unknown>) : {};
  const ok = (v: unknown) => typeof v === "number" || typeof v === "boolean" || (typeof v === "string" && LITERAL.test(v));
  const kept = Object.fromEntries(OPAQUE_KEYS.flatMap((k) => (ok(d[k]) ? [[k, d[k]]] : [])));
  return finErrorRaw(e.code, scrubbedMessage(e.code), kept);
}

/**
 * A store or registry read for a plugin's call: a refusal is `opaque`, and a throw or a defect
 * (a stored row that does not decode: its message can quote the row) is an opaque `INTERNAL`.
 */
export function storeRead<A>(read: () => Effect.Effect<A, FinError>): Effect.Effect<A, FinError> {
  return Effect.suspend(read).pipe(
    Effect.mapError(opaque),
    Effect.catchDefect(() => Effect.fail(opaque(finError("INTERNAL", "a store read failed")))),
  );
}

export function retired(): FinError {
  return finError(
    "PLUGIN_AUTHORITY_RETIRED",
    "this plugin process serves an authority that was retired (a credential or agent session changed)",
    { retryable: true },
    "Run the command again: it starts under the current authority.",
  );
}

function protocolError(method: string, error: string): FinError {
  return finError("PLUGIN_PROTOCOL", `the ${method} call's params do not decode: ${error}`, { method, error });
}

/** A job's `rev`: its `CommandRun.rev`, or its `FileRun.snapshot.rev`, when its params carry one. */
function revOfParams(job: JobView): number | undefined {
  const r = (job.params as { rev?: unknown } | null)?.rev ?? fileSnapshotOf(job)?.rev;
  return typeof r === "number" ? r : undefined;
}

/** The branch a call of `job` reads: its command's `branch` (Task 9's `CommandRun`), or its file run's snapshot's. */
function branchOfJob(job: JobView): string | undefined {
  const b = (job.params as { branch?: unknown } | null)?.branch ?? fileSnapshotOf(job)?.branch;
  return typeof b === "string" ? b : undefined;
}

/** `text` cut to whole lines so that its JSON encoding stays within `VIEW_BYTES`. */
function capView(lines: ReadonlyArray<string>): string {
  const out: string[] = [];
  let size = 2;
  for (const l of lines) {
    const n = Buffer.byteLength(JSON.stringify(l)) - 1; // the line's escapes plus its newline
    if (size + n > VIEW_BYTES - 64) {
      out.push(`… ${lines.length - out.length} more lines cut at ${VIEW_BYTES} bytes`);
      break;
    }
    out.push(l);
    size += n;
  }
  return out.join("\n");
}

export function makeHostCalls(h: HostCallsDeps) {
  /** Each job's pinned snapshot, released when the job ends (`release`). */
  const pins = new Map<string, Promise<Pinned>>();
  /** The pins that were read, by job: what `pinAt` answers without waiting (released with `pins`). */
  const read = new Map<string, Pinned>();
  /**
   * Snapshots a command run read when it was submitted (Task 9, `hold`), one per run, by the
   * handle its `CommandRun.snapshot` names: a job of that run reads exactly it, and no other
   * run's (a rewind or rebuild can reach the same rev in a newer history generation).
   */
  const held = new Map<string, { project: string; branch: string; pin: Pinned }>();
  const analysisCalls = makeAnalysisCalls();
  const submits = makeJobSubmits();
  /** The known roots of `project`'s text (#697). */
  const textRoots = (project: string): readonly string[] => h.rootsOf?.(project) ?? hostRoots();

  const pinned = (deps: CallDeps, job: JobView, project: string, branch: string): Effect.Effect<Pinned, FinError> =>
    Effect.suspend(() => {
      let p = pins.get(job.id);
      const handle = heldOfJob(job);
      const h = handle === undefined ? undefined : held.get(handle.id);
      const seeded = h !== undefined && h.project === project && h.branch === branch && h.pin.rev === revOfParams(job) ? h : undefined;
      // A file job reads its hold or nothing, on every page: a released hold is never served,
      // neither from the live branch nor from this job's earlier pages (8L Task 4).
      if (handle?.strict === true && seeded === undefined) {
        return Effect.fail(finError("INVALID_REQUEST", "the snapshot this job was submitted with is no longer held", { method: "project.snapshot", reason: "snapshotReleased" }));
      }
      if (p === undefined && seeded !== undefined) {
        p = Promise.resolve(seeded.pin);
        pins.set(job.id, p);
        read.set(job.id, seeded.pin);
      }
      if (p === undefined) {
        const reading = Effect.runPromise(Effect.map(storeRead(() => deps.snapshot(project, branch)), (s) => pinOf(s, textRoots(project))));
        p = reading;
        pins.set(job.id, reading);
        // A failed read is not kept: the next call reads again.
        reading.then(
          (pin) => void (pins.get(job.id) === reading && read.set(job.id, pin)),
          () => void (pins.get(job.id) === reading && pins.delete(job.id)),
        );
      }
      const got = p;
      return Effect.tryPromise({ try: () => got, catch: (e) => toFinError(e) });
    });

  /**
   * Where `job` reads `project`'s `branch` without reading it: the snapshot pinned for it, else the
   * one held for its run; `undefined` when it has neither (it read nothing, so nothing says where
   * what it sends was made), or its pin's read failed.
   */
  const snapshotAt = (job: JobView, project: string, branch: string): Effect.Effect<{ readonly rev: number; readonly generation: unknown } | undefined> =>
    Effect.suspend(() => {
      const at = (pin: Pinned) => ({ rev: pin.rev, generation: pin.generation ?? null });
      const p = pins.get(job.id);
      if (p !== undefined) return Effect.orElseSucceed(Effect.map(Effect.tryPromise(() => p), at), () => undefined);
      const handle = heldOfJob(job);
      const h = handle === undefined ? undefined : held.get(handle.id);
      return Effect.succeed(h !== undefined && h.project === project && h.branch === branch && h.pin.rev === revOfParams(job) ? at(h.pin) : undefined);
    });

  /** One analysis call's view of its job (`calls-analysis.ts`): assets read through the store, refusals opaque. */
  const analysisCall = (deps: CallDeps, ctx: CallCtx, narrowed: JobRights, branch: string | undefined): AnalysisCall => ({
    job: ctx.job,
    jobDir: ctx.jobDir,
    rights: narrowed,
    branch,
    assets: (project, b) => Effect.map(storeRead(() => deps.snapshot(project, b)), (snap) => (snap.project as { assets?: Record<string, Record<string, unknown>> } | null)?.assets ?? {}),
    hide: opaque,
  });

  const act = (deps: CallDeps, ctx: CallCtx, narrowed: JobRights, method: ServedMethod, params: Record<string, unknown>, branch: string | undefined): Effect.Effect<unknown, FinError> =>
    Effect.gen(function* () {
      const job = ctx.job;
      const plugin = ctx.via?.plugin ?? "";
      switch (method) {
        case "log": {
          h.log.call(ctx.workerKey ?? `job:${job.id}`, plugin, String(params["level"]), String(params["msg"]));
          return {};
        }
        case "project.snapshot":
        case "project.view": {
          const project = projectOfJob(job);
          if (project === undefined || branch === undefined) {
            return yield* Effect.fail(finError("INVALID_REQUEST", `${method} needs a job of a project and branch`, { method, reason: "noProject" }));
          }
          const pin = yield* pinned(deps, job, project, branch);
          if (method === "project.view") {
            const range = typeof params["range"] === "string" ? params["range"] : undefined;
            const budget = typeof params["budget"] === "number" ? params["budget"] : undefined;
            const v = yield* Effect.try({ try: () => pluginProjectView(pin.seen, range, budget), catch: (e) => toFinError(e) });
            return { text: capView(v.lines) };
          }
          const pages = Math.max(1, Math.ceil(pin.bytes.length / PAGE_BYTES));
          const page = typeof params["page"] === "number" ? params["page"] : 0;
          if (page >= pages) return yield* Effect.fail(finError("INVALID_REQUEST", `page ${page} is past the snapshot's ${pages} pages`, { page, pages }));
          const bytes = pin.bytes.subarray(page * PAGE_BYTES, (page + 1) * PAGE_BYTES);
          return { bytesB64: bytes.toString("base64"), page, pages, rev: pin.rev };
        }
        case "net.fetch": {
          // The approved origins are the job's `net` grants (narrowing keeps grants as they are).
          const origins = (ctx.rights?.grants ?? []).flatMap((g) => (g.perm === "net" ? g.origins : []));
          const call = { jobId: job.id, plugin, origins, kind: job.kind };
          return yield* Effect.tryPromise({ try: () => h.egress.fetch(call, params as unknown as NetFetch), catch: (e) => toFinError(e) });
        }
        case "net.read":
          return yield* Effect.try({ try: () => h.egress.read(job.id, params as unknown as NetRead), catch: (e) => toFinError(e) });
        case "media.pcm":
        case "analysis.get":
        case "analysis.find":
          return yield* analysisCalls.act(deps.analysis, analysisCall(deps, ctx, narrowed, branch), method, params);
        case "job.submit": {
          const c = analysisCall(deps, ctx, narrowed, branch);
          return yield* submits.act(deps.jobs, { ...job, ...(ctx.host === undefined ? {} : { host: ctx.host }) }, ctx.owner, narrowed, params as unknown as JobSubmit, (fp) => analysisCalls.reaches(deps.analysis, c, fp), analysisCalls.admit);
        }
        case "ui.state.set":
        case "ui.notify":
        case "ui.reveal": {
          const ui = h.ui?.();
          if (ui === undefined) return yield* Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not serve plugin UI calls", { method }));
          const project = projectOfJob(job);
          const at = method === "ui.state.set" && project !== undefined && branch !== undefined ? yield* snapshotAt(job, project, branch) : undefined;
          return yield* ui.act(ctx, narrowed, method, params, branch, at);
        }
      }
    });

  /** A method this host does not serve: the feature id it arrives under (arch D39, #300). */
  const featureMissing = (method: string, feature: string): FinError =>
    finError("INVALID_REQUEST", `${method} is not served by this host (it needs ${feature})`, { method, feature, reason: "featureMissing" });

  const serve: OnCall = (ctx, method, raw) =>
    Effect.gen(function* () {
      // Typed by fin-plugin-api, served from 8C Task 16: refused as a feature this host lacks
      // (and does not announce, `processes.ts`).
      if ((PENDING_METHODS as ReadonlyArray<string>).includes(method)) {
        return yield* Effect.fail(featureMissing(method, `call:${method}`));
      }
      const decoded = decodePluginCall(method, raw);
      if (!decoded.ok) {
        if ("feature" in decoded) return yield* Effect.fail(featureMissing(method, decoded.feature));
        if ("unknown" in decoded) return yield* Effect.fail(finError("INVALID_REQUEST", `there is no host method ${method}`, { method, reason: "unknownMethod" }));
        return yield* Effect.fail(protocolError(method, decoded.error));
      }
      const job = ctx.job;
      if (ctx.role !== "worker" || ctx.via === undefined || ctx.rights === undefined) {
        return yield* Effect.fail(finError("PLUGIN_PROTOCOL", "host calls come from a plugin job's worker", { method, reason: "notPluginJob" }));
      }
      // The authority is the job's: the process's key must still be the key the job runs under.
      // A process with no known key (neither a warm worker's tag nor a cold spawn's record) is
      // refused too: the check fails closed (review of Task 7).
      const key = ctx.workerKey !== undefined ? bareKey(ctx.workerKey) : h.coldKey(job.id);
      if (key === undefined || key !== h.keyNow(job)) return yield* Effect.fail(retired());
      const deps = h.deps();
      if (deps === undefined) return yield* Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not serve plugin calls yet", { method }));
      const narrowed = narrowRights(ctx.rights, deps.live(ctx.owner));
      if (narrowed instanceof FinError) return yield* Effect.fail(narrowed);
      const m = method as ServedMethod;
      const reach: ReachDeps = { ...deps.reach, subtree: (...a) => storeRead(() => deps.reach.subtree(...a)) };
      const branch = yield* authorizeMethod(narrowed, m, { project: projectOfJob(job), branch: branchOfJob(job) }, reach);
      return yield* act(deps, ctx, narrowed, m, decoded.params as Record<string, unknown>, branch ?? branchOfJob(job));
    });

  /** JSON bytes of `v`; 0 when it does not serialise (a count never fails a call). */
  const size = (v: unknown): number => {
    try {
      return v === undefined ? 0 : Buffer.byteLength(JSON.stringify(v) ?? "");
    } catch {
      return 0;
    }
  };

  /** `serve`, counted for `plugin.stats` while it counts: answers, refusals and defects (`INTERNAL`). */
  const onCall: OnCall = (ctx, method, raw) =>
    Effect.suspend(() => {
      const run = serve(ctx, method, raw);
      const stats = h.stats;
      const plugin = ctx.via?.plugin;
      if (stats === undefined || plugin === undefined || !stats.counting()) return run;
      const started = performance.now();
      const micros = (): number => Math.round((performance.now() - started) * 1000);
      const bytesIn = size(raw);
      return run.pipe(
        Effect.tap((reply) => Effect.sync(() => stats.call(plugin, method, micros(), undefined, bytesIn, size(reply)))),
        Effect.tapError((e) => Effect.sync(() => stats.call(plugin, method, micros(), e.code, bytesIn, 0))),
        Effect.tapDefect(() => Effect.sync(() => stats.call(plugin, method, micros(), "INTERNAL", bytesIn, 0))),
      );
    });

  return {
    onCall,
    /**
     * Holds `pin` (`project`'s `branch` read when a command was submitted, Task 9) until
     * `release`: a job whose `CommandRun.snapshot` is `id` (and whose project, branch and rev
     * are the pin's) reads it, so the rev and history a command commits from are every page's.
     */
    hold(project: string, branch: string, pin: Pinned): { readonly id: string; readonly release: () => void } {
      // Random: a counter would tell plugins how many runs the server has served.
      const id = `s${randomBytes(12).toString("hex")}`;
      held.set(id, { project, branch, pin });
      return { id, release: () => void held.delete(id) };
    },
    /** Whether `id` holds `project`'s `branch` at `rev` (a `plugin.file` job's `prepare`, 8L Task 4). */
    isHeld(id: string, project: string, branch: string, rev: number): boolean {
      const h = held.get(id);
      return h !== undefined && h.project === project && h.branch === branch && h.pin.rev === rev;
    },
    /** How many submitted snapshots are held (tests). */
    heldSnapshots: (): number => held.size,
    /**
     * Where `jobId` read, if its pin's read has answered (8K Task 10: a render's state is kept
     * there, `documents.ts`); `undefined` when it read nothing yet.
     */
    pinAt(jobId: string): { readonly rev: number; readonly generation: unknown } | undefined {
      const pin = read.get(jobId);
      return pin === undefined ? undefined : { rev: pin.rev, generation: pin.generation ?? null };
    },
    /** `jobId` ended: its pinned snapshot and its held response bodies go. */
    release(jobId: string): void {
      pins.delete(jobId);
      read.delete(jobId);
      h.egress.release(jobId);
      analysisCalls.release(jobId);
      submits.release(jobId);
    },
    /** The analysis calls' per-job state (tests). */
    analysis: analysisCalls,
    /** `job.submit`'s chains (tests). */
    submits,
    /** How many jobs hold a pinned snapshot (tests). */
    pinnedJobs: (): number => pins.size,
  };
}

export type HostCalls = ReturnType<typeof makeHostCalls>;
