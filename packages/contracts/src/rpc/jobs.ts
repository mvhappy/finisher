// The jobs feature (#230): the job engine's RPCs (5C-2, spec §6.7), their rules and their streams.
// Payloads are in `job-rpcs.ts` and `jobs.ts`.
import { Schema } from "effect";
import { Rpc } from "effect/rpc";
import { FinError } from "../errors.ts";
import { JobIdPayload, JobWatchEventSchema, JobsListOfViews, JobsListPayload, JobsListSuccess, JobsSubmitPayload, JobsTargetPayload, JobsTargetSuccess, JobsWaitPayload, JobsWatchPayload, JobsWorkersSuccess } from "../job-rpcs.ts";
import { JobViewSchema } from "../jobs.ts";
import type { Scope } from "../scope-names.ts";
import type { RuleFacts, RulesFor } from "./rule.ts";

export const RPCS = [
  // 5C-2: the job engine (spec §6.7). Others' jobs and jobs out of reach are `JOB_NOT_FOUND`.
  Rpc.make("jobs.submit", { payload: JobsSubmitPayload, success: JobViewSchema, error: FinError }),
  Rpc.make("jobs.get", { payload: JobIdPayload, success: JobViewSchema, error: FinError }),
  Rpc.make("jobs.list", { payload: JobsListPayload, success: JobsListSuccess, error: FinError }),
  Rpc.make("jobs.wait", { payload: JobsWaitPayload, success: JobsListOfViews, error: FinError }),
  Rpc.make("jobs.watch", { payload: JobsWatchPayload, success: JobWatchEventSchema, error: FinError, stream: true }),
  Rpc.make("jobs.cancel", { payload: JobIdPayload, success: JobViewSchema, error: FinError }),
  Rpc.make("jobs.pause", { payload: JobsTargetPayload, success: JobsTargetSuccess, error: FinError }),
  Rpc.make("jobs.resume", { payload: JobsTargetPayload, success: JobsTargetSuccess, error: FinError }),
  Rpc.make("jobs.workers", { payload: Schema.Struct({}), success: JobsWorkersSuccess, error: FinError }),
] as const;

/** Acting on one job: one's own (or one the caller cannot see) takes `jobs.submit`, another's `jobs.control`. */
const jobControl = (facts: RuleFacts): ReadonlyArray<Scope> => (facts.job === "other" ? ["jobs.control"] : ["jobs.submit"]);

export const RULES: RulesFor<typeof RPCS> = {
  // The job engine (5C-2, spec §6.7). None writes through the store's guard (no `writes`); none of
  // the job scopes is human-only, but a kind's own scopes join `jobs.submit` and may be (then the
  // confirmation applies by default). Ownership and reach are the handler's (`jobs/access.ts`).
  "jobs.submit": { scopes: ["jobs.submit"], resolve: ["jobProject", "jobKind"], escalate: (_, facts) => facts.kindScopes ?? [] },
  "jobs.get": { scopes: ["jobs.read"], resolve: ["job"] },
  "jobs.list": { scopes: ["jobs.read"], resolve: ["jobProject"] },
  "jobs.wait": { scopes: ["jobs.read"] },
  "jobs.watch": { scopes: ["jobs.read"] },
  "jobs.cancel": { scopes: ["jobs.read"], resolve: ["job"], escalate: (_, facts) => jobControl(facts) },
  // `{all}` and `jobs.workers` act on every project's jobs and processes: `jobs.control` and a
  // principal that reaches every project (review M2).
  "jobs.pause": {
    scopes: ["jobs.read"],
    resolve: ["job"],
    escalate: (p, facts) => (p.all === true ? ["jobs.control"] : jobControl(facts)),
    allProjects: (p) => p.all === true,
  },
  "jobs.resume": {
    scopes: ["jobs.read"],
    resolve: ["job"],
    escalate: (p, facts) => (p.all === true ? ["jobs.control"] : jobControl(facts)),
    allProjects: (p) => p.all === true,
  },
  "jobs.workers": { scopes: ["jobs.control"], allProjects: () => true },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = ["jobs.watch"];
