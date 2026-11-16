// 7F's `PostRender` for `media.render` (6E Decision 19), fired by the kind's success path once per
// job: the kind records `postRender: true` on the job's entry in `<server-data>/media/exports.json`
// first, so a rerun of `onSucceeded` (also after a restart) does not fire it again. The hook
// engine is made after the job kinds are registered (`agent/wiring.ts`), so the kind holds this
// binder and `startAgentReviews` binds it; before that, or in a server without hooks, nothing
// fires. `PostRender` stays listed `inert` until Task 14 removes the marker; observing it here is
// the source that marker waits for.
import type { JobOwner, JobView } from "@finisher/contracts";
import type { HookEngine } from "../hooks/engine.ts";
import { type Invoker, type LiveInvoker, systemInvoker } from "../plugins/host/rights.ts";

/** `PostRender`'s payload (Decision 19): codes only, the destination in Decision 17's form. */
export interface PostRenderPayload {
  readonly jobId: string;
  readonly projectId: string;
  readonly timeline: string;
  readonly template: string;
  readonly purpose: string;
  readonly destination: { readonly external: boolean; readonly name?: string; readonly path?: string };
  readonly bytes: number;
  readonly frames: number;
  readonly durationS: number;
  readonly warnings: ReadonlyArray<string>;
}

const identity = (owner: JobOwner, project: string): Invoker =>
  owner.kind === "system" ? systemInvoker(owner.id) : { kind: owner.kind, id: owner.id, scopes: [], projects: [project] };

export class RenderHooks {
  #engine: Pick<HookEngine, "observe"> | undefined;
  #invoker: LiveInvoker | undefined;

  /** The hook engine `PostRender` goes to, and the owners' live principals. */
  bind(engine: Pick<HookEngine, "observe">, invoker?: LiveInvoker): void {
    this.#engine = engine;
    this.#invoker = invoker;
  }

  /** Observes `PostRender` for `job` (queued off the caller's path by the hook engine). */
  postRender(job: JobView, payload: PostRenderPayload): void {
    const engine = this.#engine;
    if (engine === undefined) return;
    const principal = this.#invoker?.(job.owner) ?? identity(job.owner, payload.projectId);
    engine.observe("PostRender", { projectId: payload.projectId, principal, names: [job.kind] }, payload);
  }
}
