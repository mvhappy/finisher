// A render's output minutes for `where.minutesOver` (plan 7G Task 13, Decision 19; OD10): the only
// limit on renders is the bundled `default.render-long-draft` (`ask render` over 10 minutes of
// output in `draft`), so the rule reads what the call would produce, from the call itself, never
// from what `fin` says about it nor from a wall-clock estimate of the job:
// - `media.render {from?, to?, timeline?, branch?}` (`fin render`, or any client): `[from, to)`;
//   a missing `to` is the end of the timeline (the named one, else the first, as the RPC takes
//   it) at the branch's head (default `main`), a missing `from` is 0;
// - `jobs.submit {kind: media.render, params: {from, to}}`: the range in the job's params.
// A time that is not a rational, or a timeline that cannot be read, is not known: the condition
// does not hold (the RPC refuses such a call itself, `INVALID_TIME` / `NOT_FOUND`).
//
// The head read for a missing `to` is the render's too (#20): the measure returns it
// (`Measured.read`), the policy passes it on (`HeadRead`, `chain/policy.ts`) and `media.render`
// renders that snapshot, so a commit between the policy and the render cannot lengthen what was
// measured.
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import type { HeadRead, PolicyInput } from "../chain/policy.ts";
import { MEDIA_RENDER } from "../jobs/kinds/media.render.ts";
import { extent, type Rat, rational, type TimelineJson } from "../media/look.ts";

const field = (v: unknown, key: string): unknown => (v !== null && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>)[key] : undefined);

/** A time field: absent, a rational, or not one (`null`). */
function time(v: unknown): Rat | undefined | null {
  if (v === undefined) return undefined;
  return typeof v === "string" ? (rational(v) ?? null) : null;
}

/**
 * The output duration of a render's range in milliseconds: `to − from`, `from` 0 when absent and
 * `to` the timeline's `end` when absent; `undefined` when it cannot be known (a time that is not
 * a rational, no `to` and no `end`).
 */
export function renderOutputMs(range: { readonly from?: unknown; readonly to?: unknown }, end?: Rat): number | undefined {
  const from = time(range.from);
  const to = time(range.to);
  if (from === null || to === null) return undefined;
  const f = from ?? { n: 0n, d: 1n };
  const t = to ?? end;
  if (t === undefined) return undefined;
  // (t − f) seconds as ms, in exact integers until the last division.
  const num = (t.n * f.d - f.n * t.d) * 1000n;
  const den = t.d * f.d;
  return Number(num) / Number(den);
}

/** What the minutes source reads of the project registry: the branch head's timelines. */
export interface RenderMinutesDeps {
  resolveBranch(projectId: string, ref: string): Effect.Effect<string, FinError>;
  snapshot(projectId: string, branch: string): Effect.Effect<{ readonly rev: number; readonly project: unknown }, FinError>;
}

/** A call's output minutes (`undefined`: not known), and the head read they were measured at (none: no read). */
export interface Measured {
  readonly minutes?: number | undefined;
  readonly read?: HeadRead | undefined;
}

/** The end of the render's timeline at its branch's head, and that read; `undefined` when it cannot be read. */
function timelineEnd(d: RenderMinutesDeps, payload: unknown): Effect.Effect<{ readonly end?: Rat; readonly read: HeadRead } | undefined> {
  const projectId = field(payload, "projectId");
  if (typeof projectId !== "string") return Effect.succeed(undefined);
  const ref = field(payload, "branch");
  const named = field(payload, "timeline");
  return Effect.gen(function* () {
    const sent = typeof ref === "string" ? ref : "main";
    const branch = yield* d.resolveBranch(projectId, sent);
    const snapshot = yield* d.snapshot(projectId, branch);
    const timelines = (field(snapshot.project, "timelines") ?? []) as ReadonlyArray<TimelineJson>;
    const tl = typeof named === "string" ? timelines.find((t) => t.id === named) : timelines[0];
    const read: HeadRead = { projectId, ref: sent, branch, snapshot };
    return tl === undefined ? { read } : { end: extent(tl), read };
  }).pipe(Effect.orElseSucceed(() => undefined));
}

/**
 * `CommandRulesOptions.minutes` (`handlers.ts`): a render's output minutes, from `media.render`'s
 * payload or a `media.render` job's params, with the head read a missing `to` was measured at;
 * none for any other call.
 */
export function renderMinutes(d: RenderMinutesDeps): (input: PolicyInput) => Effect.Effect<Measured> {
  return (input) =>
    Effect.gen(function* () {
      let ms: number | undefined;
      let read: HeadRead | undefined;
      if (input.tag === "media.render") {
        const p = input.payload;
        const head = field(p, "to") === undefined ? yield* timelineEnd(d, p) : undefined;
        read = head?.read;
        ms = renderOutputMs({ from: field(p, "from"), to: field(p, "to") }, head?.end);
      } else if (input.tag === "jobs.submit" && field(input.payload, "kind") === MEDIA_RENDER) {
        // Unreachable today: no media kind is `rpc: true`, so `jobs.submit` refuses a `media.render`
        // job (`JOB_KIND_UNKNOWN`) after the policy. Were one made submittable, a job whose range
        // cannot be read would be unknown minutes here, which do not hold (fails open): such a
        // change must make unknown minutes ask in this branch.
        const params = field(input.payload, "params");
        ms = renderOutputMs({ from: field(params, "from"), to: field(params, "to") });
      }
      return { ...(ms === undefined ? {} : { minutes: ms / 60_000 }), ...(read === undefined ? {} : { read }) };
    });
}
