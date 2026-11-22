// The engine's side of fin-node's `JobHost` (5C-1 plan Task 9a): routes the host's events by
// process id to the runner that spawned the process, and by group id to whoever waits for the
// group to empty, and turns an `ExitInfo` into a `worker.exit` reason and, when the exit ends a
// job, its error. A process's `spawn` has resolved, and the code after its `await` has run,
// before its first event (`spawned`) arrives (Task 6 review), so the listener is always in place;
// an event for an id nobody spawned is dropped (9a review L4).
//
// Windows (plan 7C Decision 18, the Windows side of Task 12): an AppContainer process reaches
// only what the ACL broker granted, so each spawn's table (`JobHost.aclGrants`, from the same
// mapping as the spawner's) is granted before the spawn, its own entries under an owner of the
// process (`proc:<start>-<n>`, unique across starts) revoked at its exit (a failed revoke stays
// in the broker's log for the next start's sweep), and a job visiting a warm worker is granted
// to it for the attempt (`visit`). A grant waits for the revokes still running: a retry of a
// job grants the same (path, capability) pairs as the attempt that just exited, and the broker
// holds one owner per pair. Off Windows, or with a host that answers no table (tests), nothing
// is granted.
import { basename } from "node:path";
import { randomBytes } from "node:crypto";
import type {
  AclGrant,
  ExitReason,
  Hello,
  HostMsg,
  JobGroupSpec,
  JobHostCaps,
  JobHostEvent,
  JobHostExitInfo,
  JobHostKillReason,
  JobHostOptions,
  JobSpawnRequest,
  JobWatch,
  WorkerMsg,
} from "@finisher/core-types";
import type { FinError } from "@finisher/contracts";
import { JobHost, type JobHostSendResult, sandboxVisitGrant } from "@finisher/fin-node";
import { finError } from "../errors.ts";
import { type AclBroker, grantTable } from "../sandbox/broker.ts";
import { isResourceFault } from "./isolation.ts";
import { currentSandboxStatus } from "../sandbox/status.ts";

export type { JobHostExitInfo, JobSpawnRequest } from "@finisher/core-types";

/** What `send` did. Never a cause: why a process is gone arrives with its `exit`. */
export type SendResult = JobHostSendResult;

/** The part of fin-node's `JobHost` the engine uses (tests pass a fake, 9a review). */
export interface JobHostLike {
  caps(): JobHostCaps;
  /** The ACEs a spawn needs on Windows (fin-node's `JobHost.aclGrants`; fakes may omit it). */
  aclGrants?(req: JobSpawnRequest): AclGrant[];
  openGroup(spec: JobGroupSpec): number;
  spawn(group: number, req: JobSpawnRequest): Promise<number>;
  send(proc: number, msg: HostMsg): JobHostSendResult;
  watch(proc: number, w: JobWatch | null): void;
  closeStdin(proc: number): void;
  killGroup(group: number, reason: JobHostKillReason): Promise<void>;
  closeGroup(group: number): void;
  shutdown(graceMs: number): Promise<void>;
  readonly killProcForTest?: ((proc: number) => void) | undefined;
  readonly abandonForTest?: ((proc: number, holdMs?: number) => void) | undefined;
}

/** Starts a host whose events go to `onEvent` (default: fin-node's `JobHost.start`). */
export type JobHostFactory = (opts: JobHostOptions, onEvent: (e: JobHostEvent) => void) => Promise<JobHostLike>;

/** What a process's owner receives, in order: `hello`, messages and `stderr` lines, then `exit`. */
export type ProcEvent =
  | { readonly type: "hello"; readonly hello: Hello }
  | { readonly type: "message"; readonly msg: WorkerMsg; readonly memory?: number }
  | { readonly type: "stderr"; readonly line: string }
  | { readonly type: "exit"; readonly info: JobHostExitInfo };

/** Receives each event with its process id. */
export type ProcListener = (e: ProcEvent, proc: number) => void;

/** A live process, for `workers()`. */
export interface ProcView {
  readonly proc?: number;
  readonly group: number;
  readonly role: "worker" | "helper";
  readonly family: string;
  readonly job?: string;
  readonly pid?: number;
  readonly spawnedAt: number;
}

type Log = (level: "debug" | "warning" | "error", message: string) => void;

export class EngineHost {
  readonly #host: JobHostLike;
  readonly #caps: JobHostCaps;
  readonly #listeners = new Map<number, ProcListener>();
  readonly #groups = new Map<number, Array<() => void>>();
  readonly #live = new Map<object, { view: ProcView }>();
  readonly #byProc = new Map<number, object>();
  readonly #clock: () => number;
  #log: Log = () => {};
  /** Windows: the server's ACL broker (inactive elsewhere). */
  #acl: AclBroker | undefined;
  /** Each live process's broker owner, revoked at its exit. */
  readonly #owners = new Map<number, string>();
  /**
   * Plugin processes of one key share one owner (#444): their grants are the key's (its
   * temp, its call capability), so two processes of one key would name the same (path, SID)
   * under two owners, which the broker refuses. Each grants its table under it; revoked with the
   * last one's exit.
   */
  readonly #shared = new Map<string, { count: number; granted: Promise<unknown> }>();
  /** This start's part of every owner name. */
  readonly #run = randomBytes(4).toString("hex");
  #nextOwner = 0;
  /** Revokes still running. */
  readonly #revoking = new Set<Promise<void>>();
  /** A process reported `abandoned` has really exited (Decision 18). */
  onAbandonedExit: (proc: number) => void = () => {};

  private constructor(host: JobHostLike, clock: () => number, router: { deliver: (e: JobHostEvent) => void }) {
    this.#host = host;
    this.#caps = host.caps();
    this.#clock = clock;
    router.deliver = (e) => this.#deliver(e);
  }

  /** Starts the host (`factory`: fin-node's by default). `log` receives what the engine logs about processes. */
  static async start(opts: JobHostOptions, clock: () => number, log: Log, factory: JobHostFactory = (o, f) => JobHost.start(o, f), acl?: AclBroker): Promise<EngineHost> {
    let early: JobHostEvent[] | undefined = [];
    const router = {
      deliver: (e: JobHostEvent): void => {
        early?.push(e);
      },
    };
    const host = await factory(opts, (e) => router.deliver(e));
    const engineHost = new EngineHost(host, clock, router);
    engineHost.#log = log;
    engineHost.#acl = acl?.active === true && host.aclGrants !== undefined ? acl : undefined;
    for (const e of early) router.deliver(e);
    early = undefined;
    return engineHost;
  }

  caps(): JobHostCaps {
    return this.#caps;
  }

  #deliver(e: JobHostEvent): void {
    switch (e.type) {
      case "spawned":
        return;
      case "groupEmpty": {
        const waiters = this.#groups.get(e.group);
        this.#groups.delete(e.group);
        for (const w of waiters ?? []) w();
        return;
      }
      case "abandonedExit":
        try {
          this.onAbandonedExit(e.proc);
        } catch (err) {
          this.#log("error", `the abandoned-exit handler threw: ${(err as Error).stack ?? String(err)}`);
        }
        return;
    }
    const listener = this.#listeners.get(e.proc);
    if (listener === undefined) {
      // Nobody spawned this id (or its exit was handled): dropped, never held (9a review L4).
      this.#log("debug", `job host: a ${e.type} event of unknown process ${e.proc} was dropped`);
      return;
    }
    const ev: ProcEvent =
      e.type === "hello"
        ? { type: "hello", hello: e.hello }
        : e.type === "message"
          ? e.memory === undefined
            ? { type: "message", msg: e.msg }
            : { type: "message", msg: e.msg, memory: e.memory }
          : e.type === "stderr"
            ? { type: "stderr", line: e.line }
            : { type: "exit", info: e.info };
    if (ev.type === "hello") this.#notePid(e.proc, ev.hello.pid);
    if (ev.type === "exit") this.#gone(e.proc);
    try {
      listener(ev, e.proc);
    } catch (err) {
      this.#log("error", `a job process listener threw: ${(err as Error).stack ?? String(err)}`);
    }
  }

  #notePid(proc: number, pid: number): void {
    const key = this.#byProc.get(proc);
    const entry = key === undefined ? undefined : this.#live.get(key);
    if (entry !== undefined) entry.view = { ...entry.view, pid };
  }

  #gone(proc: number): void {
    const owner = this.#owners.get(proc);
    if (owner !== undefined) {
      this.#owners.delete(proc);
      void this.#release(owner);
    }
    this.#listeners.delete(proc);
    const key = this.#byProc.get(proc);
    this.#byProc.delete(proc);
    if (key !== undefined) this.#live.delete(key);
  }

  openGroup(spec: JobGroupSpec): number {
    return this.#host.openGroup(spec);
  }

  /** Calls `f` once the group's last process exited. */
  onGroupEmpty(group: number, f: () => void): void {
    const list = this.#groups.get(group) ?? [];
    list.push(f);
    this.#groups.set(group, list);
  }

  /** Spawns a process whose events go to `listener`. It counts as live from this call until its `exit`. */
  async spawn(group: number, req: JobSpawnRequest, listener: ProcListener, job?: string): Promise<number> {
    const key = {};
    const view: ProcView = { group, role: req.role, family: req.family, spawnedAt: this.#clock(), ...(job === undefined ? {} : { job }) };
    this.#live.set(key, { view });
    const acl = this.#acl;
    const keyOwner = req.profile === "plugin" ? `key:${this.#run}-${basename(req.cwd)}` : undefined;
    const owner = acl === undefined ? undefined : (keyOwner ?? `proc:${this.#run}-${++this.#nextOwner}`);
    let proc: number;
    try {
      // Before the process exists: what its container may reach. Each spawn grants its own
      // table (a key's processes can differ: its holder's data, so its container); one of a
      // plugin key after the key's previous grant settled, where equal entries change nothing.
      if (acl !== undefined && owner !== undefined) {
        const shared = keyOwner === undefined ? undefined : this.#shared.get(keyOwner);
        const before = shared === undefined ? this.#revoked() : shared.granted.catch(() => {});
        const granted = before.then(() => grantTable(acl, this.#host.aclGrants!(req), { owner }));
        if (shared !== undefined) {
          shared.count += 1;
          shared.granted = granted;
        } else if (keyOwner !== undefined) this.#shared.set(keyOwner, { count: 1, granted });
        await granted;
      }
      proc = await this.#host.spawn(group, req);
    } catch (e) {
      this.#live.delete(key);
      if (owner !== undefined) await this.#release(owner);
      throw e;
    }
    if (owner !== undefined) this.#owners.set(proc, owner);
    // Before any event of the process: the host delivers `spawned` only after this code ran.
    const entry = this.#live.get(key);
    if (entry !== undefined) entry.view = { ...entry.view, proc };
    this.#byProc.set(proc, key);
    this.#listeners.set(proc, listener);
    return proc;
  }

  /**
   * Windows: grants the job directory `jobDir`, visiting the warm worker of `workerDir`, to
   * that worker for the attempt (plan 7C Decision 19: a moved directory keeps its own access);
   * answers the revoke, to run before the directory moves back. A no-op answer where the broker
   * is inactive or the host does not confine warm workers per job.
   */
  async visit(workerDir: string, jobDir: string, jobId: string): Promise<() => Promise<void>> {
    const acl = this.#acl;
    if (acl === undefined || !this.#caps.perJobGrants) return async () => {};
    const owner = `job:${jobId}`;
    const g = sandboxVisitGrant(workerDir, jobDir);
    try {
      await this.#revoked();
      await grantTable(acl, [g], { owner });
    } catch (e) {
      await this.#revoke(owner);
      throw e;
    }
    return () => this.#revoke(owner);
  }

  /** A process lets go of `owner`: revoked unless another process of its plugin key holds it. */
  #release(owner: string): Promise<void> {
    const shared = this.#shared.get(owner);
    if (shared !== undefined) {
      shared.count -= 1;
      if (shared.count > 0) return Promise.resolve();
      this.#shared.delete(owner);
    }
    return this.#revoke(owner);
  }

  #revoke(owner: string): Promise<void> {
    const p = (async () => {
      try {
        await this.#acl?.revoke(owner);
      } catch (e) {
        // It stays pending in the broker's log; the next start's sweep completes it.
        this.#log("warning", `job host: revoking ${owner}'s grants failed: ${(e as Error).message}`);
      }
    })();
    this.#revoking.add(p);
    void p.then(() => this.#revoking.delete(p));
    return p;
  }

  /** Once every revoke started so far has ended. */
  async #revoked(): Promise<void> {
    while (this.#revoking.size > 0) await Promise.all([...this.#revoking]);
  }

  /** Enqueues; `full` and `gone` say only that nothing was queued (the cause comes with `exit`). */
  send(proc: number, msg: HostMsg): SendResult {
    return this.#host.send(proc, msg);
  }

  watch(proc: number, w: JobWatch | null): void {
    this.#host.watch(proc, w);
  }

  closeStdin(proc: number): void {
    this.#host.closeStdin(proc);
  }

  /** Kills the group and resolves once its processes exited or were abandoned; a closed group is a no-op. */
  killGroup(group: number, reason: JobHostKillReason): Promise<void> {
    return this.#host.killGroup(group, reason);
  }

  /** Queues the group's release; after `shutdown` there is nothing left to release. */
  closeGroup(group: number): void {
    try {
      this.#host.closeGroup(group);
    } catch (e) {
      this.#log("debug", `closeGroup(${group}): ${(e as Error).message}`);
    }
  }

  shutdown(graceMs: number): Promise<void> {
    return this.#host.shutdown(graceMs);
  }

  /** The processes spawned and not yet exited (spawns in flight included). */
  processes(): ProcView[] {
    return [...this.#live.values()].map((e) => e.view);
  }

  /** The test-hooks build's direct process kill (a crash), or `undefined`. */
  get killProcForTest(): ((proc: number) => void) | undefined {
    return this.#host.killProcForTest;
  }

  /** The test-hooks build's abandonment: the process's exit is held `holdMs` once seen. */
  get abandonForTest(): ((proc: number, holdMs?: number) => void) | undefined {
    return this.#host.abandonForTest;
  }
}

/** A process exit as `worker.exit`'s reason and, when it ends a job, the job's error. */
export interface ExitVerdict {
  readonly reason: ExitReason;
  readonly error: FinError;
}

const KILL_REASONS: Partial<Record<JobHostKillReason, ExitReason>> = {
  cancel: "cancelled",
  recycle: "recycled",
  idleExpired: "idleExpired",
  hung: "hung",
};

/**
 * What the host lacks, from the line a worker printed before exit 78 (`… the sandbox needs
 * <need>`). Any other failure (a policy that would not build) names no path here: the full line
 * stays in the server log through the worker's stderr.
 */
export function sandboxNeed(stderrTail: string): string {
  const line = stderrTail.trim().split("\n").at(-1) ?? "";
  const m = /the sandbox needs (.+)$/.exec(line);
  return m?.[1] === undefined ? "a sandbox policy this host can apply" : m[1].slice(0, 200);
}

/**
 * The verdict for a process's exit. `ended`: the job already has its answer (`result` or
 * `error`), so a clean exit is `done`; otherwise the exit is the job's failure (Decision 31's
 * causes, classified by Task 10). A crash's `error.details` carry the exit code or signal and
 * `stderrTail` (stored in control.db only, never the journal). `kernelMemory` (the host's
 * `caps().cgroupMemory`, when the caller knows it): `false` marks an OOM as the sampler's
 * (`details.sampled`), whose timing decided it (6D Task 14).
 */
export function exitVerdict(info: JobHostExitInfo, ended: boolean, kernelMemory?: boolean): ExitVerdict {
  const facts: Record<string, unknown> = {};
  if (info.code !== undefined) facts.exitCode = info.code;
  if (info.signal !== undefined) facts.signal = info.signal;
  const tail = info.stderrTail === "" ? {} : { stderrTail: info.stderrTail };
  switch (info.reason) {
    case "exited":
      if (ended && info.code === 0) return { reason: "done", error: finError("WORKER_CRASHED", "the worker exited", facts) };
      if (!ended && isResourceFault(info)) {
        return { reason: "crashed", error: finError("WORKER_CRASHED", "a mapped file or disk failed under the worker", { ...facts, resourceFault: true, ...tail }) };
      }
      return {
        reason: "crashed",
        error: finError("WORKER_CRASHED", ended ? "the worker crashed after its answer" : "the worker exited without an answer", { ...facts, ...tail }),
      };
    case "resourceFault":
      return {
        reason: "crashed",
        error: finError("WORKER_CRASHED", "a mapped file or disk failed under the worker", { ...facts, resourceFault: true, ...tail }),
      };
    case "hung":
      return { reason: "hung", error: finError("WORKER_HUNG", "the worker stopped answering", facts) };
    case "stalled":
      return { reason: "stalled", error: finError("JOB_STALLED", "the job made no progress for too long", facts) };
    case "timedOut":
      return { reason: "killed", error: finError("JOB_TIMEOUT", "the job ran past its time limit", facts) };
    case "oom":
      return {
        reason: "oom",
        error: finError("WORKER_OOM", "the job's processes passed their memory limit", {
          ...facts,
          ...(info.memoryPeak === undefined ? {} : { used: info.memoryPeak }),
          ...(kernelMemory === false ? { sampled: true } : {}),
        }),
      };
    case "noHello":
      return { reason: "spawnFailed", error: finError("WORKER_UNAVAILABLE", "the worker did not start in time", { reason: "noHello" }) };
    case "abandoned":
      return { reason: "abandoned", error: finError("WORKER_CRASHED", "the worker did not exit when killed", { ...facts, abandoned: true }) };
    case "killed":
      return {
        reason: KILL_REASONS[info.kill] ?? "killed",
        error:
          info.kill === "cancel"
            ? finError("JOB_CANCELLED", "the job was cancelled")
            : info.kill === "hung"
              ? finError("WORKER_HUNG", "the worker stopped reading its input", facts)
              : finError("WORKER_CRASHED", `the worker was killed (${info.kill})`, { ...facts, killed: info.kill }),
      };
    case "protocolError":
      return { reason: "protocolError", error: finError("WORKER_CRASHED", `the worker broke the protocol: ${info.what}`, { protocol: info.what, ...tail }) };
    case "spawnFailed":
      // The spawner refused the request: a profile in `READY` that cannot apply (sp8b Task 16).
      if (refusedBySandbox(info)) return { reason: "spawnFailed", error: sandboxRefusal(info) };
      // Exit 78 before `hello`: the requested self-sandbox could not be applied (fail closed,
      // plan 7C). Its stderr line names what the host lacks.
      if (info.what === "selfSandbox") {
        return {
          reason: "spawnFailed",
          error: finError("SANDBOX_UNAVAILABLE", "the worker's sandbox could not be applied, so it did not start", {
            profile: "worker",
            os: currentSandboxStatus().os,
            need: sandboxNeed(info.stderrTail),
          }),
        };
      }
      return { reason: "spawnFailed", error: finError("WORKER_UNAVAILABLE", `the worker could not start: ${info.what}`, { reason: "spawnFailed", what: info.what }) };
    case "protocolMismatch":
      return {
        reason: "protocolError",
        error: finError("WORKER_PROTOCOL_MISMATCH", "the worker speaks another protocol version", { expected: info.expected, got: info.got }),
      };
    case "pluginProtocol":
      // A plugin process of another plugin protocol major, or a pre-release one without
      // `hello.plugin.protocol` (arch D46, #312): the plugin family maps it to `PLUGIN_PROTOCOL`.
      return {
        reason: "protocolError",
        error: finError("WORKER_PROTOCOL_MISMATCH", `the plugin speaks plugin protocol ${info.plugin}, the host ${info.host}`, { host: info.host, plugin: info.plugin }),
      };
  }
}

/**
 * Whether a spawn failed because the sandbox spawner refused it (`SANDBOX_UNAVAILABLE: the
 * <profile> profile …`, fin-sandbox's `prepare`): the one place the prefix is recognised.
 */
export function refusedBySandbox(info: JobHostExitInfo): boolean {
  return info.reason === "spawnFailed" && REFUSED.test(info.what);
}

const REFUSED = /^spawner refused: SANDBOX_UNAVAILABLE: the (worker|plugin) profile\b/;

/** The job's error for a start the sandbox spawner refused: `SANDBOX_UNAVAILABLE {profile, os, need}`, the same on the warm and the cold path. */
export function sandboxRefusal(info: JobHostExitInfo): FinError {
  const what = info.reason === "spawnFailed" ? info.what : "";
  return finError("SANDBOX_UNAVAILABLE", "the process's sandbox could not be applied, so it did not start", {
    profile: REFUSED.exec(what)?.[1] ?? "plugin",
    os: currentSandboxStatus().os,
    need: what,
  });
}
