// A fake job engine for the media checks' look tests (#568, #569): each submit is a job the test
// ends by hand (`pass`, `fail`), joined by an equal submit while it is live (the kinds' dedupe by
// BLAKE3 and faces), and a job's state is the test's (`queued` until `run`, `pause`, `resume`);
// `get` and `cancel` as the engine's (a cancel ends a queued or paused job `cancelled`).
import type { JobView } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../../src/errors.ts";
import type { CheckEngine } from "../../src/media/look-check-wait.ts";

type Params = { readonly fingerprint: string; readonly blake3: string; readonly faces?: unknown };
export interface FakeJob {
  readonly id: string;
  readonly params: Params;
  state: "queued" | "running" | "paused" | "succeeded" | "failed" | "cancelled";
  readonly done: Promise<JobView>;
  end: (v: JobView) => void;
}

/** `staged`: whether a job's input is still held (else a pass ends it `JOB_INPUT_INVALID`, as the kinds' prepare). */
export function fakeCheckEngine(staged: (p: Params) => boolean = () => true) {
  const jobs: FakeJob[] = [];
  const calls = { submit: 0, wait: 0, get: 0, cancel: 0 };
  const live = (j: FakeJob) => j.state === "queued" || j.state === "running" || j.state === "paused";
  const key = (p: Params) => JSON.stringify([p.blake3, p.faces ?? null]);
  const engine = {
    submit: (_owner: unknown, spec: { params: Params }) =>
      Effect.sync(() => {
        calls.submit += 1;
        const joined = jobs.find((j) => live(j) && key(j.params) === key(spec.params));
        if (joined !== undefined) return { id: joined.id } as JobView;
        let resolve!: (v: JobView) => void;
        const done = new Promise<JobView>((r) => (resolve = r));
        const job: FakeJob = {
          id: `j${jobs.length + 1}`,
          params: spec.params,
          state: "queued",
          done,
          end: (v) => {
            if (!live(job)) return;
            job.state = v.state as FakeJob["state"];
            resolve(v);
          },
        };
        jobs.push(job);
        return { id: job.id } as JobView;
      }),
    wait: (ids: readonly string[], opts: { timeoutMs: number }) => {
      calls.wait += 1;
      const job = jobs.find((j) => j.id === ids[0]) as FakeJob;
      return Effect.promise(() => job.done).pipe(
        Effect.map((v) => [v]),
        Effect.timeoutOrElse({ duration: opts.timeoutMs, orElse: () => Effect.fail(finError("WAIT_TIMEOUT", "the wait ran out")) }),
      );
    },
    get: (id: string) =>
      Effect.sync(() => {
        calls.get += 1;
        const job = jobs.find((j) => j.id === id) as FakeJob;
        return { id, state: job.state } as JobView;
      }),
    cancel: (id: string) =>
      Effect.sync(() => {
        calls.cancel += 1;
        const job = jobs.find((j) => j.id === id) as FakeJob;
        if (job.state === "queued" || job.state === "paused") job.end({ id, state: "cancelled", error: { code: "JOB_CANCELLED", message: "cancelled", details: {} } } as unknown as JobView);
        return { id, state: job.state } as JobView;
      }),
  };
  const fail = (job: FakeJob, code: string) => job.end({ id: job.id, state: "failed", error: { code, message: code, details: {} } } as unknown as JobView);
  /** Ends `job` with `result`, or `JOB_INPUT_INVALID` when its input is no longer held. */
  const pass = (job: FakeJob, result: object) =>
    staged(job.params) ? job.end({ id: job.id, state: "succeeded", result } as unknown as JobView) : fail(job, "JOB_INPUT_INVALID");
  return { engine: engine as unknown as CheckEngine, jobs, calls, pass, fail };
}

/** A pass of an SVG check's params (64 × 32, no fonts; the faces asked for). */
export const svgPass = (p: Params) => ({
  fingerprint: p.fingerprint,
  blake3: p.blake3,
  size: { width: 64, height: 32 },
  fonts: [],
  raster: { width: 4096, height: 2048 },
  ...(p.faces === undefined ? {} : { faces: p.faces }),
  millis: 1,
});

/** A pass of a template check's params. */
export const templatePass = (p: Params) => ({ blake3: p.blake3, frames: 1, millis: 1 });

/** Polls `cond` until it holds (or fails the test after `ms`). */
export async function until(cond: () => boolean, ms = 10_000): Promise<void> {
  const end = Date.now() + ms;
  while (!cond()) {
    if (Date.now() > end) throw new Error("timed out waiting");
    await new Promise((r) => setTimeout(r, 10));
  }
}

export const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
