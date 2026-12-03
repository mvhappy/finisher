// Submit and wait (spec §6.1, 5C-1 plan Decision 27): a submit is validated (kind, params,
// the kind's project rules, `maxAttempts`, files, pools and stuck pools), answered from an equal
// `idemKey` of the same scope (D3: another scope is `IDEM_KEY_REUSED`, a finished job replays) or an active `dedupeKey` (promoting it, spec 5 §6.2), refused past the queue limit or the owner's own limit
// (5C-2 review M4), then inserted, indexed and dispatched in its own turn. `wait` resolves once all (or `any`) of the jobs finished, or fails `WAIT_TIMEOUT`.
import { type FinError, isJobRights, JOB_OWNER_LIMIT, type JobOwner, type JobRights, type JobView, samePrincipal } from "@finisher/contracts";
import { validateJobParams } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import { type Engine, finished, MAX_ATTEMPTS_LIMIT, type SubmitSpec } from "./engine.ts";
import { idemScope } from "./idem-scope.ts";
import { resolveOrFn, validateMappedFiles } from "./kinds.ts";
import { jobNotFound, ownerKey, ownerLimited } from "./access.ts";
import { viewOf } from "./store.ts";

export function submitJob(e: Engine, owner: JobOwner, spec: SubmitSpec): JobView {
  const { store } = e.d;
  if (e.closing) throw finError("WORKER_UNAVAILABLE", "the job engine is closing", { reason: "closing" });
  const kind = e.kinds.kind(spec.kind);
  if (kind === undefined) throw finError("JOB_KIND_UNKNOWN", `no job kind ${spec.kind}`, { kind: spec.kind });
  // The one admission every job meets, `jobs.submit`'s and every typed RPC's (7G Task 13).
  const forbidden = e.admission?.(owner, { kind: kind.kind, ...(spec.via === undefined ? {} : { via: spec.via }), ...(spec.host === undefined ? {} : { host: spec.host }) });
  if (forbidden !== undefined) throw forbidden;
  const checked = validateJobParams(kind.kind, kind.version, spec.params);
  if (!checked.ok) throw finError("JOB_PARAMS_INVALID", `the params of ${kind.kind} are invalid: ${checked.errors.join("; ")}`, { errors: checked.errors });
  const params = checked.params;
  const family = e.kinds.family(kind.family);
  if (family !== undefined && (family.profile === "plugin" || family.pluginId !== undefined)) {
    pluginJobRights(kind.kind, owner, spec);
    const refused = family.checkRights?.(owner, spec.rights as JobRights);
    if (refused !== undefined) throw refused;
  }
  if (kind.requiresProject === true && spec.project === undefined) {
    throw finError("INVALID_REQUEST", `a ${kind.kind} job names its project`, { field: "project", kind: kind.kind });
  }
  const outside = kind.paramsReach?.(params as never, { project: spec.project }) ?? [];
  if (outside.length > 0) throw finError("JOB_PARAMS_INVALID", `the params of ${kind.kind} reach outside the job's project: ${outside.join("; ")}`, { errors: [...outside] });
  const max = spec.maxAttempts;
  if (max !== undefined && !(Number.isInteger(max) && max >= 1 && max <= MAX_ATTEMPTS_LIMIT)) {
    const errors = [`maxAttempts: an integer from 1 to ${MAX_ATTEMPTS_LIMIT}, not ${JSON.stringify(max)}`];
    throw finError("JOB_PARAMS_INVALID", `the job's ${errors[0] as string}`, { errors });
  }
  if (kind.files !== undefined && typeof kind.files === "function") {
    const errors = validateMappedFiles(kind.files(params as never));
    if (errors.length > 0) throw finError("JOB_PARAMS_INVALID", `the job's files are invalid: ${errors.join("; ")}`, { errors });
  }
  for (const pool of resolveOrFn(kind.resources, params as never)) {
    if (e.d.pools.size(pool) === undefined) throw finError("WORKER_UNAVAILABLE", `no resource pool ${pool}`, { pool });
    if (e.d.pools.stuck(pool)) {
      throw finError("RESOURCE_STUCK", `the resource pool ${pool} is stuck`, { pool }, "processes on it did not exit when killed: wait for them, or check the disk");
    }
  }
  const scope = { owner, kind: kind.kind, kindVersion: kind.version, params, project: spec.project, library: spec.library };
  const idem = spec.idemKey === undefined ? undefined : idemScope(scope);
  if (spec.idemKey !== undefined) {
    const same = store.idemRow(owner, spec.idemKey);
    if (same !== undefined) {
      // A row from before jobs 0006 has no stored scope: its own columns give it.
      const held = same.idemScope ?? idemScope(same);
      if (held !== idem) {
        throw finError(
          "IDEM_KEY_REUSED",
          `idemKey ${spec.idemKey} already names job ${same.id}, submitted with another kind, project, branch or params`,
          { idemKey: spec.idemKey, jobId: same.id },
          "send a new --idem-key for a different job; resend the same request to get that job back",
        );
      }
      // The same request again replays its job, whatever its state: a rerun takes a new key (D3).
      return e.view(same.id) ?? viewOf(same);
    }
  }
  const dedupeKey = kind.dedupe?.(params as never, spec.host);
  if (dedupeKey !== undefined) {
    // The owner's own only (5C-2 Decision 7): another owner's job is one this caller may not see.
    const active = store.activeByDedupe(kind.kind, dedupeKey, owner) ?? (kind.rememberPoison === true ? store.poisonedByDedupe(kind.kind, dedupeKey, owner) : undefined);
    if (active !== undefined) {
      // A request above `background` joining it promotes a background-QoS job (spec 5 §6.2, #84).
      const priority = spec.priority ?? kind.defaultPriority;
      if (priority !== "background") e.promote(active.id, priority);
      return e.view(active.id) ?? active;
    }
  }
  if (e.unfinished >= e.d.queueLimit) {
    throw finError("JOB_QUEUE_FULL", "the job queue is full", { limit: e.d.queueLimit }, "wait for jobs to finish, or cancel some");
  }
  const ownerLimit = e.d.ownerLimit ?? JOB_OWNER_LIMIT;
  if (ownerLimited(owner) && (e.owned.get(ownerKey(owner)) ?? 0) >= ownerLimit) {
    throw finError("JOB_QUEUE_FULL", `this ${owner.kind} already has ${ownerLimit} unfinished jobs`, { limit: ownerLimit, reason: "owner" }, "wait for your jobs to finish, or cancel some");
  }
  const priority = spec.priority ?? kind.defaultPriority;
  const view = store.insert({
    kind: kind.kind,
    kindVersion: kind.version,
    family: kind.family,
    params,
    owner,
    priority,
    maxAttempts: max ?? kind.maxAttempts ?? (priority === "interactive" ? 2 : 3),
    ...(spec.via === undefined ? {} : { via: spec.via }),
    ...(spec.rights === undefined ? {} : { rights: spec.rights }),
    ...(spec.host === undefined ? {} : { host: spec.host }),
    ...(spec.project === undefined ? {} : { project: spec.project }),
    ...(spec.library === undefined ? {} : { library: spec.library }),
    ...(spec.parent === undefined ? {} : { parent: spec.parent }),
    ...(spec.idemKey === undefined || idem === undefined ? {} : { idemKey: spec.idemKey, idemScope: idem }),
    ...(dedupeKey === undefined ? {} : { dedupeKey }),
  });
  e.unfinished++;
  e.countOwned(owner, 1);
  e.publish({ type: "state", job: view });
  e.enqueue(view, kind);
  // A warm job with a ready worker of its key goes to it now, without `schedule()` (Decision 35).
  if (!e.warmPools.handOff(view.id)) e.pump();
  return e.view(view.id) ?? view;
}

/**
 * A plugin family's job (sp8b Task 6) names its plugin (`via`) and carries its rights
 * (invoker ∩ grants, `plugins/host/rights.ts`), built for this owner: the host checks every
 * host call and commit against them, so a job without them would run with no bound.
 */
function pluginJobRights(kind: string, owner: JobOwner, spec: SubmitSpec): void {
  if (spec.via === undefined || spec.via.plugin === "") throw finError("INVALID_REQUEST", `a ${kind} job names its plugin`, { field: "via", kind });
  if (!isJobRights(spec.rights)) throw finError("INVALID_REQUEST", `a ${kind} job carries its rights`, { field: "rights", kind });
  const p = spec.rights.principal;
  if (!samePrincipal(p, owner)) throw finError("INVALID_REQUEST", `a ${kind} job's rights are its owner's`, { field: "rights", kind });
}

export function waitJobs(e: Engine, ids: ReadonlyArray<string>, opts: { readonly any?: boolean; readonly timeoutMs: number }): Effect.Effect<ReadonlyArray<JobView>, FinError> {
  return Effect.suspend(() => {
    for (const id of ids) if (e.d.store.get(id) === undefined) return Effect.fail(jobNotFound(id));
    const check = (): JobView[] | undefined => {
      const views = ids.map((id) => e.view(id) as JobView);
      const n = views.filter(finished).length;
      return (opts.any === true ? n > 0 : n === views.length) ? views : undefined;
    };
    const now = check();
    if (now !== undefined) return Effect.succeed(now);
    return Effect.callback<ReadonlyArray<JobView>, FinError>((resume) => {
      let cancel = (): void => {};
      const cleanup = (): void => {
        cancel();
        for (const id of ids) e.unwait(id, onDone);
      };
      const onDone = (): void => {
        const views = check();
        if (views === undefined) return;
        cleanup();
        resume(Effect.succeed(views));
      };
      cancel = e.d.timers.after(opts.timeoutMs, () => {
        cleanup();
        resume(
          Effect.fail(
            finError("WAIT_TIMEOUT", `the jobs did not finish within ${opts.timeoutMs} ms`, { jobs: [...ids], timeoutMs: opts.timeoutMs }, "the jobs keep running: wait for them again, or cancel them"),
          ),
        );
      });
      for (const id of ids) e.addWaiter(id, onDone);
      // A job that ended between the first check and the registration notified no one: check
      // again now that the waiters are in (#938 round 5; an unbounded wait would hang).
      onDone();
      return Effect.sync(cleanup);
    });
  });
}
