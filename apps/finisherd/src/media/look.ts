// `media.look` (6A plan Task 13): the RPC that submits a `media.look` job for a timeline at some
// times and, with `wait`, answers its `LookResult` once the frames are in their final place.
//
// The handler reads the branch head once (`rev`, the timelines, their extents), resolves the
// timeline to its id, refuses times outside `[0, extent]` (`INVALID_RANGE`: `eval_frame` past
// the end answers an empty plan, which is not an error there), and submits the job with the
// head it read (its rev, and its generation in the job's host state: `head-host.ts`), so equal
// looks of one head coalesce (`lookDedupe`). The job's `prepare` reads the head again when it
// runs, which other authors may have moved on: a waited answer names the rev drawn (the
// `LookResult`'s), a queued one the rev read as it was submitted (#688). Unless `FIN_GPU=software` it
// first waits for the capability answer (6D review S1): the answer pins the media GPU adapter
// and retires the workers spawned before it, so the look runs on a pinned worker. Everything
// else (the plan hashes, the inputs, the render, moving the PNGs) is the kind's
// (`jobs/kinds/media.look.ts`).
//
// With `agents.frames` withholding frames for the project (#365, `held-frames.ts`), a look naming
// `out` from an agent is refused `EXPORT_DESTINATION {reason: framesWithheld}` before anything
// runs: an agent or MCP principal, or a person's principal from an agent session's process
// (AM-Q6). A person keeps `out`; a look naming none goes to the server-only held folder. An
// agent's look naming `out` while frames are sent leaves `{agentOut: true}` in its job's host
// state, so the job refuses the folder too if frames are withheld by the time it moves them. An
// agent's answer blanks the `file` of every frame in the held folder (`hideHeldFiles`).
import { actsForAgent, type FinError, type JobOwner, type JobView } from "@finisher/contracts";
import type { LookParams } from "@finisher/core-types";
import { Effect } from "effect";
import { finError, finErrorRaw } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_LOOK } from "../jobs/kinds/media.look.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { beforeGpuJob } from "./caps.ts";
import { heldOutRefused, hideHeldFiles, type LookHost } from "./held-frames.ts";
import type { AgentOrigin } from "../connections.ts";
import { deadlineIn, waitLeft, within } from "./deadline.ts";
import { lookWire } from "./wire-names.ts";
import { BUDGETS } from "@finisher/contracts/budgets";

/** At most this many times in one look (`LOOK_MAX_TIMES`). */
export const LOOK_MAX_TIMES = 64;
/** The longest side of a frame (`LOOK_MAX_SIDE`). */
export const LOOK_MAX_SIDE = 8192;
/** How long a look is held, the capability answer it waits for first included (the budget
 * table, D4; one deadline, `deadline.ts`): with `wait`, for the job too; without, for the
 * capability answer alone. */
export const LOOK_WAIT_MS = BUDGETS.serverWaitMs.look;

export interface MediaRpcDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "snapshot" | "resolveBranch">;
  readonly engine: Pick<JobEngine, "submit" | "wait">;
}

/** `look`'s: the cached capability answer (`media/caps.ts`), which a look waits for ([`beforeGpuJob`]). */
export interface LookDeps extends MediaRpcDeps {
  readonly capabilities?: (owner: JobOwner) => Effect.Effect<unknown, FinError>;
  /** The deadline's length (tests); default [`LOOK_WAIT_MS`]. */
  readonly waitMs?: number;
  /** Whether `agents.frames` withholds frames for a project now (#365, `held-frames.ts` `framesHeld`); absent: never. */
  readonly framesHeld?: (projectId: string) => boolean;
  /** The held-frames root's spellings (`heldFramesRoots`): an agent's answer names no file below them; absent: none. */
  readonly heldRoots?: readonly string[];
}

export interface LookRequest {
  readonly projectId: string;
  readonly branch?: string | undefined;
  readonly timeline?: string | undefined;
  readonly at: ReadonlyArray<string>;
  readonly out?: string | undefined;
  readonly size?: { readonly width: number; readonly height: number } | undefined;
  readonly wait?: boolean | undefined;
  /** Read originals only (`fin look --originals`): a layer never reads a proxy. */
  readonly originals?: boolean | undefined;
}

export interface Rat {
  readonly n: bigint;
  readonly d: bigint;
}

/** `"n"` or `"n/d"` (any spelling: it is sent on in lowest terms), else `undefined`. */
export function rational(s: string): Rat | undefined {
  const m = /^(-?\d{1,38})(?:\/(\d{1,38}))?$/.exec(s);
  if (m === null) return undefined;
  const d = m[2] === undefined ? 1n : BigInt(m[2]);
  return d === 0n ? undefined : { n: BigInt(m[1] as string), d };
}

/** `a ≤ b`, both denominators positive. */
export const le = (a: Rat, b: Rat): boolean => a.n * b.d <= b.n * a.d;

interface Item {
  readonly start: string;
  readonly duration: string;
}
export interface TimelineJson {
  readonly id: string;
  readonly tracks?: ReadonlyArray<{ readonly items?: ReadonlyArray<Item> }>;
}

/** The end of the last item of `tl` (0 for an empty timeline). */
export function extent(tl: TimelineJson): Rat {
  let end: Rat = { n: 0n, d: 1n };
  for (const track of tl.tracks ?? []) {
    for (const item of track.items ?? []) {
      const s = rational(item.start);
      const d = rational(item.duration);
      if (s === undefined || d === undefined) continue;
      const e: Rat = { n: s.n * d.d + d.n * s.d, d: s.d * d.d };
      if (le(end, e)) end = e;
    }
  }
  return end;
}

const gcd = (a: bigint, b: bigint): bigint => {
  let [x, y] = [a < 0n ? -a : a, b];
  while (y !== 0n) [x, y] = [y, x % y];
  return x;
};

/** `r` in lowest terms, as `fin-core` spells a rational: `n`, or `n/d` with `d > 1`. */
export const show = (r: Rat): string => {
  const g = gcd(r.n, r.d) || 1n;
  const [n, d] = [r.n / g, r.d / g];
  return d === 1n ? `${n}` : `${n}/${d}`;
};

const rangeError = (field: string, message: string, details: Record<string, unknown>, fix: string): FinError => finError("INVALID_RANGE", message, { field, ...details }, fix);

/** The checks that need no project. */
function checkRequest(r: LookRequest): FinError | undefined {
  if (r.at.length < 1 || r.at.length > LOOK_MAX_TIMES) {
    return rangeError("at", `a look takes 1 to ${LOOK_MAX_TIMES} times, not ${r.at.length}`, { count: r.at.length, min: 1, max: LOOK_MAX_TIMES }, "send fewer times, or look in several calls");
  }
  if (r.size !== undefined) {
    const { width, height } = r.size;
    for (const [name, v] of [["width", width], ["height", height]] as const) {
      if (!Number.isInteger(v) || v < 1 || v > LOOK_MAX_SIDE) {
        return rangeError("size", `size.${name} ${v} is outside 1 to ${LOOK_MAX_SIDE}`, { [name]: v, min: 1, max: LOOK_MAX_SIDE }, `each side of a look is 1 to ${LOOK_MAX_SIDE} pixels`);
      }
    }
  }
  return undefined;
}

/** A finished job's result, or its error. */
/** The job's `LookResult` as the answer names it (`lookWire`: `frames` as `stills`, #571; #771's renames). */
const answerOf = lookWire;

function resultOf(job: JobView, hide: readonly string[]): Effect.Effect<unknown, FinError> {
  if (job.state === "succeeded") return Effect.succeed(answerOf(hide.length === 0 ? job.result : hideHeldFiles(job.result, hide)));
  const e = job.error;
  return Effect.fail(
    e === undefined
      ? finError("JOB_FAILED", `the look ended ${job.state}`, { job: job.id, state: job.state })
      : finErrorRaw(e.code, e.message, e.details, e.fix),
  );
}

/**
 * `media.look`. Errors: `PROJECT_NOT_FOUND`, `BRANCH_NOT_FOUND`, `NOT_FOUND` (the timeline),
 * `INVALID_RANGE` (a time outside the timeline, too many times, a side out of range),
 * `INVALID_TIME` (a time that is not a rational), `EXPORT_DESTINATION` (`reason:
 * framesWithheld`: an agent's `out` while frames are withheld, module docs), then the job's own
 * (`CODEC_UNAVAILABLE` is not one: it travels in `skipped`; `GPU_UNAVAILABLE`, `WORKER_*`, …).
 * `origin`: the agent session's process the request came from whatever its principal, or a peer
 * that could not be checked (the chain's, AM-Q6); `undefined` for a person's own.
 */
export function look(deps: LookDeps, owner: JobOwner, req: LookRequest, origin: () => AgentOrigin | undefined = () => undefined): Effect.Effect<unknown, FinError> {
  return Effect.gen(function* () {
    const bad = checkRequest(req);
    if (bad !== undefined) return yield* Effect.fail(bad);
    const from = actsForAgent(owner) ? undefined : origin();
    const agent = actsForAgent(owner) || from !== undefined;
    if (req.out !== undefined && agent && deps.framesHeld?.(req.projectId) === true) return yield* Effect.fail(heldOutRefused(req.out, from));
    yield* deps.registry.ensure(req.projectId);
    const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch ?? "main");
    const snap = yield* deps.registry.snapshot(req.projectId, branch);
    const timelines = ((snap.project as { timelines?: ReadonlyArray<TimelineJson> } | null)?.timelines ?? []) as ReadonlyArray<TimelineJson>;
    const tl = req.timeline === undefined ? timelines[0] : timelines.find((t) => t.id === req.timeline);
    if (tl === undefined) {
      const what = req.timeline ?? "(first)";
      return yield* Effect.fail(
        finError("NOT_FOUND", `timeline ${what} does not exist`, { id: what, kind: "timeline", known: timelines.map((t) => t.id) }, "use the id of an existing timeline"),
      );
    }
    const end = extent(tl);
    const times: string[] = [];
    for (const at of req.at) {
      const t = rational(at);
      if (t === undefined) {
        return yield* Effect.fail(
          finError("INVALID_TIME", `at ${JSON.stringify(at)} is not a rational number of seconds`, { field: "at", value: at }, 'send seconds as "12" or "1001/30000"'),
        );
      }
      if (t.n < 0n || !le(t, end)) {
        return yield* Effect.fail(
          rangeError("at", `time ${show(t)} is outside timeline ${tl.id} (0 to ${show(end)} seconds)`, { at: show(t), timeline: tl.id, duration: show(end) }, `look at a time from 0 to ${show(end)}`),
        );
      }
      times.push(show(t));
    }
    const params: LookParams = {
      projectId: req.projectId,
      branch,
      rev: snap.rev,
      timeline: tl.id,
      at: times,
      outName: "look",
      planSamples: [],
      ...(req.size === undefined ? {} : { size: { width: req.size.width, height: req.size.height } }),
      ...(req.out === undefined ? {} : { outDir: req.out }),
      ...(req.originals === true ? { originals: true } : {}),
    };
    // One deadline for the capability answer and the job (D4): a slow answer leaves the job
    // the rest, and one past the deadline is not waited for (the look runs unpinned, as after
    // a failed ask).
    const deadline = deadlineIn(deps.waitMs ?? LOOK_WAIT_MS);
    yield* within(beforeGpuJob(deps.capabilities, owner), deadline, () => Effect.void);
    // An agent's folder: the job checks the setting again when it moves the frames (module docs).
    // The head read, by its generation too: the job's identity (`lookDedupe`, `head-host.ts`).
    const host: LookHost = { generation: snap.generation, ...(req.out !== undefined && agent ? { agentOut: true as const } : {}) };
    const job = yield* deps.engine.submit(owner, { kind: MEDIA_LOOK, params, project: req.projectId, host });
    // The job by its id, as every answer names a job (#571 item 4): `jobs.get` has its view.
    // Queued, the head read as it was submitted (`rev`, #688): the job draws the head its
    // `prepare` reads when it runs, this one or a later one, which its result names.
    if (req.wait === false) return { job: job.id, rev: snap.rev };
    const [done] = yield* deps.engine.wait([job.id], { timeoutMs: waitLeft(deadline) }).pipe(
      Effect.mapError((e) => (e.code === "WAIT_TIMEOUT" ? finError(e.code, e.message, { ...(e.details as object), job: job.id }, "the look keeps running: ask for its result with its job id") : e)),
    );
    // The job's `LookResult`, which names the rev drawn (#688): `fin look` marks it as read.
    return yield* resultOf(done as JobView, agent ? (deps.heldRoots ?? []) : []);
  });
}
