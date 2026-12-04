// `job.submit {kind, params}` (plan 8C Task 16, Decision 17 and design decision 4; spec 8 §3.6,
// §3.7), after `calls.ts` checked the call's authority and the `jobs:submit` permission (cold or
// warm; a command may queue an analysis):
// - **Kinds:** only the plugin's own, which in 8C is `plugin.analyze` naming one of the calling
//   plugin's own analyzers (its installed manifest); anything else is `PLUGIN_PERMISSION_DENIED`.
//   The run's recipe names that analyzer qualified by this plugin (`<plugin>:<analyzer>`, 17-run,
//   owner decision 2026-11-27), its input and language; the run's input must be one the calling job reaches (`calls-analysis.ts`' evidence, #684
//   review B1): else a plugin could commit an artifact under another project's fingerprint,
//   which `analysis.find` would then serve to every project holding it; an unreached one is a
//   miss's `ARTIFACT_NOT_FOUND {fingerprint}`. The analyze kind's `prepare` checks the rest of
//   the params (the recipe is this run's). An analyzer the calling job's project does not offer
//   (`managed`'s `forbid.plugins` or `forbid.kinds: analyzers`, a person's own off; the offer
//   `analyzerRefusal` answers) is refused by why, `PLUGIN_NOT_ENABLED_FOR_PROJECT`. A surface's
//   render (`plugin.ui`, 8K Task 8) submits nothing: `{reason: surfaceJob}`. The host does not make the input's `pcm16m` feed for
//   a plugin's submit (Decision 16 covers `analysis.run` and the stage): an analysis whose feed
//   is missing fails at its `media.pcm` call, `ARTIFACT_NOT_FOUND {reason: feedMissing}`.
// - **The job** copies the calling job's owner (the invoker), its `via` and its project. Its
//   rights are fresh rights rebuilt from the calling job's *narrowed* scopes, projects,
//   libraries, branch and grants, with their own `rightsHash` and the class's generation now:
//   never the plugin's current grants, never wider than the caller's. Its priority is never above
//   the caller's (`normal` at most, the kind's).
// - **The cap:** 16 submits per root job: a submitted job's own submits count against the job
//   that started the chain. Counted in memory, dropped once every job of the chain ended.
// - **The decision** (8J Task 4b): the new job carries the calling job's decision of its plugin,
//   read from the job's stored host-only state (`CallCtx.host`, the engine's, never the
//   process's), for this analyzer; a hook job of an agent's or MCP client's event has none, so its
//   submit is decided here without a person (`hookDecision`).
import { actsForAgent, type FinError, type JobOwner, type JobView, type Priority } from "@finisher/contracts";
import type { JobRights, JobSubmit, Recipe } from "@finisher/core-types";
import { analysisArtifactRef } from "@finisher/fin-node";
import { Effect } from "effect";
import { analyzerRefusal, qualifiedAnalyzer } from "../../analysis/choose.ts";
import { type EgressBasis, egressHost, egressOfJob, type PluginAuthorization } from "../../agent/egress-authorization.ts";
import type { PluginRecord } from "../../agent/rules-plugin-holds.ts";
import { HOOK_KIND } from "../../jobs/kinds/plugin.hook.ts";
import { finError } from "../../errors.ts";
import type { SubmitSpec } from "../../jobs/api.ts";
import { gated, offeredLanguages, PICKER_FIX, subsetRefusal, unsupported } from "../../analysis/model-choice.ts";
import { ANALYZE_KIND, type InstalledAnalyzer } from "../../jobs/kinds/analyze.ts";
import { SURFACE_KINDS } from "./egress.ts";
import { splitVia } from "./program.ts";
import { type HashedRights, rightsHash } from "./rights.ts";

/** Decision 17: the most `job.submit` calls one chain of jobs makes. */
export const MAX_JOB_SUBMITS = 16;

export interface JobSubmitDeps {
  readonly submit: (owner: JobOwner, spec: SubmitSpec) => Effect.Effect<JobView, FinError>;
  /** The analyzers (id, artifact kind) the installed manifest of `via` (`<id>@<version>`) declares; none when it is gone. */
  readonly analyzersOf: (via: string) => ReadonlyArray<InstalledAnalyzer>;
  /** The class's authority generation now. */
  readonly generation: (cls: string) => number;
  /** Whether a person chose model `sha256` for `plugin` (8C Task 29; absent: the kind's `prepare` alone checks it). */
  readonly chosen?: (plugin: string, sha256: string) => boolean;
  /** The plugins' egress records (`agent/rules-plugin-holds.ts`), for a hook's submit (`hookDecision`); none: such a submit is refused. */
  readonly records?: (id: string) => PluginRecord | undefined;
  /** Why a plugin's analyzer may not run for a project now (default: `analyzerRefusal`, the installed offer). */
  readonly refused?: (projectId: string | undefined) => Effect.Effect<(pluginId: string) => FinError | undefined, FinError>;
}

/**
 * The decision of an analysis a hook job of an agent's or MCP client's event submits (8J Task 4b).
 * A hook job is an event's, not a call: nothing decided it and no person can be asked from inside
 * it, so `default.plugin-egress` is decided here without one: a plugin that holds neither `net`
 * nor `secrets`, or one a person ticked "agents may call this plugin unasked", gets its basis, and
 * the dispatch checks it again; any other (or a record that cannot be read) is refused.
 */
function hookDecision(deps: JobSubmitDeps, via: string, entry: string): PluginAuthorization | FinError {
  const [plugin, version] = [via.slice(0, via.lastIndexOf("@")), via.slice(via.lastIndexOf("@") + 1)];
  let record: PluginRecord | undefined;
  try {
    record = deps.records?.(plugin);
  } catch {
    record = undefined;
  }
  const egress = record === undefined || record.perms.some((p) => p === "net" || p === "secrets");
  const basis: EgressBasis | undefined = !egress ? { kind: "none" } : record?.unasked === true ? { kind: "tick", epoch: record.tick ?? "" } : undefined;
  if (record === undefined || basis === undefined || record.version !== version) {
    return finError(
      "PLUGIN_PERMISSION_DENIED",
      // The call reply carries only code, message and details (`JobError`): the way out is in the message too.
      `a hook of ${plugin} started for an agent's call cannot queue its analysis: the plugin can send data out and agents must ask before running it; a person who trusts it can let agents call it without asking (finisherd plugin agents ${plugin} allow)`,
      { perm: "jobs:submit", reason: "egressHook", plugin },
      `No person can be asked from inside a hook. A person who trusts ${plugin} can let agents call it without asking (finisherd plugin agents ${plugin} allow).`,
    );
  }
  return { plugin, version, grants: record.grants, entry, basis };
}

const RANK: Readonly<Record<Priority, number>> = { background: 0, normal: 1, interactive: 2 };

const paramsInvalid = (field: string, why: string): FinError => finError("JOB_PARAMS_INVALID", `params.${field}: ${why}`, { field });

const denied = (why: string, details: Record<string, unknown>): FinError =>
  finError("PLUGIN_PERMISSION_DENIED", `a plugin submits only its own analyses: ${why}`, { perm: "jobs:submit", ...details }, "submit plugin.analyze naming one of this plugin's own analyzers");

/** Fresh rights of the submitted job: the caller's narrowed ones, hashed again, at the generation now. */
export function submittedRights(narrowed: JobRights, generation: number): JobRights {
  const hashed: HashedRights = {
    class: narrowed.class,
    scopes: [...narrowed.scopes],
    projects: narrowed.projects === "all" ? "all" : [...narrowed.projects],
    ...(narrowed.branch == null ? {} : { branch: { ...narrowed.branch } }),
    libraries: narrowed.libraries === "all" ? "all" : [...narrowed.libraries],
    grants: narrowed.grants.map((g) => structuredClone(g)),
  };
  return { principal: { ...narrowed.principal }, ...hashed, rightsHash: rightsHash(hashed), generation };
}

export function makeJobSubmits() {
  /** Each live job of a chain → the chain's root. */
  const rootOf = new Map<string, string>();
  /** Submits per root, and the live jobs of its chain. */
  const chains = new Map<string, { count: number; live: Set<string> }>();

  const act = (
    deps: JobSubmitDeps | undefined,
    job: JobView,
    owner: JobOwner,
    narrowed: JobRights,
    p: JobSubmit,
    reached: (fingerprint: string) => Effect.Effect<boolean, FinError>,
    admit: (job: string, fingerprint: string) => void = () => {},
  ): Effect.Effect<unknown, FinError> =>
    Effect.gen(function* () {
      // A surface's render reaches no egress (8K Task 8, fc U7): a child job would (an analysis's `net`).
      if (SURFACE_KINDS.has(job.kind)) return yield* Effect.fail(denied(`a ${job.kind} job submits no jobs`, { kind: p.kind, reason: "surfaceJob" }));
      if (deps === undefined) return yield* Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not take plugin submits", { method: "job.submit" }));
      const via = job.via?.plugin ?? "";
      if (p.kind !== ANALYZE_KIND) return yield* Effect.fail(denied(`${p.kind} is not a kind it may submit`, { kind: p.kind, reason: "kind" }));
      const run = (p.params ?? {}) as { analyzer?: unknown; artifact?: unknown; recipe?: unknown; input?: { fingerprint?: unknown; language?: unknown } };
      const analyzer = run.analyzer;
      const own = typeof analyzer === "string" ? deps.analyzersOf(via).find((a) => a.id === analyzer) : undefined;
      if (own === undefined) {
        return yield* Effect.fail(denied("the analyzer is not one of its own", { kind: p.kind, reason: "analyzer", ...(typeof analyzer === "string" ? { analyzer } : {}) }));
      }
      // Its analyzers are offered where the job runs (8I Task 11c review): no manifest lookup skips the offer.
      const why = (yield* (deps.refused ?? analyzerRefusal)(job.project))(splitVia(via).id);
      if (why !== undefined) return yield* Effect.fail(why);
      // The artifact is its recipe's, of the run's input, before it can dedupe onto a live job
      // (another project's); the kind's `prepare` checks the rest. Malformed params are the engine's.
      const fingerprint = run.input?.fingerprint;
      if (run.recipe !== null && typeof run.recipe === "object") {
        const made = yield* Effect.orElseSucceed(Effect.try(() => analysisArtifactRef(run.recipe as Recipe, own.artifact)), () => undefined);
        if (made !== run.artifact) return yield* Effect.fail(paramsInvalid("artifact", "is not the id its recipe makes for the analyzer's kind"));
        const recipe = run.recipe as { spec?: { analyzer?: unknown }; input?: { fingerprint?: unknown; language?: unknown } };
        // Its own analyzer, qualified by this plugin (17-run): a recipe of another plugin's would dedupe onto its jobs.
        if (recipe.spec?.analyzer !== qualifiedAnalyzer(splitVia(via).id, own.id)) return yield* Effect.fail(paramsInvalid("recipe", "names another plugin's analyzer"));
        if (recipe.input?.fingerprint !== fingerprint) return yield* Effect.fail(paramsInvalid("recipe", "is of another input than the run reads"));
        if ((recipe.input?.language ?? null) !== (run.input?.language ?? null)) return yield* Effect.fail(paramsInvalid("recipe", "forces another language than the run is given"));
        // The models a run in its language uses, each chosen (8C Task 29), before a dedupe could join a live job.
        const models = (run as { models?: unknown }).models;
        const language = typeof recipe.input?.language === "string" ? recipe.input.language : undefined;
        if (own.row !== undefined && Array.isArray(models) && models.every((m) => typeof (m as { sha256?: unknown })?.sha256 === "string")) {
          const plugin = splitVia(via).id;
          const chosen = (sha: string) => deps.chosen?.(plugin, sha) ?? true;
          const listed = models as ReadonlyArray<{ readonly id: string; readonly sha256: string }>;
          const refusal = subsetRefusal(own.row, language, listed, chosen);
          if (refusal === "unsupported") {
            return yield* Effect.fail(unsupported(language, gated(own.row) ? [] : offeredLanguages(own.row)));
          }
          if (refusal === "models") return yield* Effect.fail(paramsInvalid("models", "is not the models a run in its language uses"));
          if (refusal === "notChosen") {
            const ids = listed.filter((m) => !chosen(m.sha256)).map((m) => m.id);
            return yield* Effect.fail(finError("MODEL_MISSING", `models ${ids.join(", ")} are not chosen on this server`, { models: ids }, PICKER_FIX));
          }
        }
      }
      if (typeof fingerprint === "string" && !(yield* reached(fingerprint))) {
        return yield* Effect.fail(finError("ARTIFACT_NOT_FOUND", "nothing in this job's reach answers that", { fingerprint }, "analyze an input of the job's own project, or of a library it may read"));
      }
      const root = rootOf.get(job.id) ?? job.id;
      const chain = chains.get(root) ?? { count: 0, live: new Set([job.id]) };
      if (chain.count >= MAX_JOB_SUBMITS) {
        return yield* Effect.fail(finError("CALL_LIMIT", `a job and the jobs it started submit at most ${MAX_JOB_SUBMITS} jobs`, { limit: MAX_JOB_SUBMITS, job: root }, "submit fewer analyses from one run"));
      }
      chain.count += 1;
      chains.set(root, chain);
      rootOf.set(job.id, root);
      const priority: Priority = RANK[job.priority] < RANK.normal ? job.priority : "normal";
      // The calling job's decision of its plugin, for this analyzer (8J Task 4 review): a submit
      // from inside a run the agent's call was decided for (`egress-authorization.ts`).
      // A hook job of an agent's or MCP client's event carries none: decided here (`hookDecision`).
      const inherited = egressOfJob(job);
      const hook = inherited === undefined && job.kind === HOOK_KIND && actsForAgent(owner) ? hookDecision(deps, via, `analyze:${own.id}`) : undefined;
      if (hook !== undefined && "code" in hook) return yield* Effect.fail(hook);
      const decided = hook ?? (inherited === undefined ? undefined : { ...inherited, entry: `analyze:${own.id}` });
      const spec: SubmitSpec = {
        kind: p.kind,
        params: p.params,
        ...egressHost(decided),
        via: { plugin: via },
        rights: submittedRights(narrowed, deps.generation(narrowed.class)),
        priority,
        ...(job.project === undefined ? {} : { project: job.project }),
      };
      const made = yield* deps.submit(owner, spec);
      // The input the new job may read when its rights are branch-limited (`calls-analysis.ts`).
      if (typeof fingerprint === "string") admit(made.id, fingerprint);
      // A deduped submit joins a job another chain may own: it keeps its root.
      if (!rootOf.has(made.id)) {
        rootOf.set(made.id, root);
        chain.live.add(made.id);
      }
      return { job: made.id };
    });

  return {
    act,
    /** `job` ended: it leaves its chain; the chain's count goes with its last job. */
    release(job: string): void {
      const root = rootOf.get(job);
      if (root === undefined) return;
      rootOf.delete(job);
      const chain = chains.get(root);
      chain?.live.delete(job);
      if (chain !== undefined && chain.live.size === 0) chains.delete(root);
    },
    /** How many chains are counted (tests). */
    chains: (): number => chains.size,
  };
}

export type JobSubmits = ReturnType<typeof makeJobSubmits>;
