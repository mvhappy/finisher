// The reviews service (5E): the store, the hub that publishes what it writes, the policy gate
// and the workflow, built once per server and shared by every transport's handlers and chains.
import type { ChainReviews } from "../chain/resolve.ts";
import type { Audit } from "../control/audit.ts";
import type { ControlStore } from "../control/db.ts";
import { Context, Effect } from "effect";
import { finError } from "../errors.ts";
import { rederive } from "./rederive.ts";
import { sweepArchives } from "./sweep.ts";
import { type PluginSuggestions, pluginSuggestions } from "./suggestions.ts";
import { PolicyGate } from "./gate.ts";
import { ReviewHub } from "./hub.ts";
import type { ReviewEngine } from "./plan.ts";
import { ReviewStore } from "./store.ts";
import type { ReviewVerdictSink } from "./verdicts.ts";
import { ReviewWorkflow } from "./workflow.ts";

export interface Reviews {
  readonly store: ReviewStore;
  readonly hub: ReviewHub;
  /** The per-project policy gate the chain and `review.policy` share (Decision 18). */
  readonly gate: PolicyGate;
  /** What the chain reads: an item's project and branches, and a project's protected branch ids. */
  readonly chain: ChainReviews;
  /** Request, refresh, get, comment, decide, merge (`merge.ts`) and close (Task 7). */
  readonly workflow: ReviewWorkflow;
}

export class ReviewsTag extends Context.Service<ReviewsTag, Reviews>()("finisherd/Reviews") {}

export interface ReviewsOptions {
  readonly clock?: () => number;
  /** The project registry's side (`registryEngine`); without it the workflow answers `INTERNAL`. */
  readonly engine?: ReviewEngine;
  readonly audit?: Pick<Audit, "append">;
  /** Where `review.verdict` entries go (`journalReviewVerdicts`); none by default. */
  readonly verdicts?: ReviewVerdictSink;
}

const noEngine = (): Effect.Effect<never, ReturnType<typeof finError>> => Effect.fail(finError("INTERNAL", "the reviews service has no project registry", { reason: "noEngine" }));
const NO_ENGINE: ReviewEngine = { resolveBranch: noEngine, branches: noEngine, plan: noEngine, drops: noEngine, write: noEngine };

export function makeReviews(control: ControlStore, options: ReviewsOptions = {}): Reviews {
  const hub = new ReviewHub();
  const store = new ReviewStore(control, options.clock, (item) => hub.publish(item));
  const gate = new PolicyGate();
  // The system's archives read the protected list and write under the gate (#367).
  const underPolicy = <A, E>(projectId: string, e: Effect.Effect<A, E>) => gate.shared(projectId, e);
  const workflow = new ReviewWorkflow({ store, engine: options.engine ?? NO_ENGINE, audit: options.audit, verdicts: options.verdicts, clock: options.clock, underPolicy });
  return { store, hub, gate, chain: { item: (id) => store.get(id), protectedBranches: (projectId) => store.policy(projectId).protected }, workflow };
}

export { registryEngine } from "./plan.ts";
export { journalReviewVerdicts } from "./verdicts.ts";

/** A project's load passes (re-derivation, then the archive sweep): begun and finished (diagnostics, tests). */
export interface LoadPasses {
  readonly started: number;
  readonly done: number;
}

/** What `startReviews` answers: `passes` counts each project's load passes since this server started. */
export interface StartedReviews {
  readonly reviews: Reviews;
  readonly suggestions: PluginSuggestions;
  readonly opened: (projectId: string) => void;
  readonly passes: (projectId: string) => LoadPasses;
}

/**
 * The reviews at server start (5E Task 8): `suggestions` is what the plugin lifecycle writes
 * through, and `opened` re-derives a loaded project's reviews (Decision 22), then runs its archive
 * sweep (#367, `sweep.ts`), in the background.
 */
export function startReviews(control: ControlStore, options: ReviewsOptions = {}): StartedReviews {
  const reviews = makeReviews(control, options);
  const counts = new Map<string, { started: number; done: number }>();
  const opened = (id: string) => {
    const c = counts.get(id) ?? { started: 0, done: 0 };
    counts.set(id, c);
    c.started++;
    void Effect.runPromise(Effect.andThen(rederive(reviews.workflow, id), sweepArchives(reviews.workflow, id)))
      .catch(() => undefined)
      .finally(() => c.done++);
  };
  return { reviews, suggestions: pluginSuggestions(reviews.store), opened, passes: (id) => ({ ...(counts.get(id) ?? { started: 0, done: 0 }) }) };
}
