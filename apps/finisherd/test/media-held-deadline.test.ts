// One deadline for a held media RPC (owner decision D4; Batch Q review of CLI-3): `media.look`
// first waits for the capability answer, `media.probeDeep` needs it, `asset.probe`'s SVG check
// may run twice. The held answer's delay is split across the phases here; the call ends within
// its budget either way, so `fin`'s read timeout (that budget plus slack) never fires first.
import type { FinError, JobView } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, expect, test } from "vitest";
import { look } from "../src/media/look.ts";
import { probeDeep } from "../src/media/probe-deep.ts";
import { OWNER } from "./support/jobs.ts";

const BUDGET = 600;
const pinned = process.env.FIN_GPU;

beforeEach(() => {
  // A look waits for the capability answer unless the GPU is software (`pinFirst`).
  process.env.FIN_GPU = "auto";
});

afterEach(() => {
  if (pinned === undefined) delete process.env.FIN_GPU;
  else process.env.FIN_GPU = pinned;
});

const project = {
  rev: 1,
  project: {
    timelines: [{ id: "tl1", tracks: [{ items: [{ start: "0", duration: "10" }] }] }],
    assets: { a1: { kind: "media", fingerprint: "fp-a1", video: { width: 160, height: 90 } } },
  },
};

/** Deps whose capability answer takes `capsMs` and whose job takes `jobMs`; records each wait's `timeoutMs`. */
function deps(capsMs: number, jobMs: number) {
  const waits: number[] = [];
  const submitted: string[] = [];
  const d = {
    waitMs: BUDGET,
    registry: {
      ensure: () => Effect.void,
      resolveBranch: (_: string, b: string) => Effect.succeed(b),
      snapshot: () => Effect.succeed(project),
    },
    engine: {
      submit: (_o: unknown, req: { kind: string }) => {
        submitted.push(req.kind);
        return Effect.succeed({ id: "j1", state: "queued" } as JobView);
      },
      wait: (_ids: ReadonlyArray<string>, opts: { timeoutMs: number }) => {
        waits.push(opts.timeoutMs);
        return jobMs <= opts.timeoutMs
          ? Effect.as(Effect.sleep(jobMs), [{ id: "j1", state: "succeeded", result: { done: true } } as unknown as JobView])
          : Effect.andThen(Effect.sleep(opts.timeoutMs), Effect.fail({ code: "WAIT_TIMEOUT", message: "timed out", details: { jobs: ["j1"] } } as FinError));
      },
    },
    capabilities: () => Effect.as(Effect.sleep(capsMs), { codecs: [], encoders: [], gpu: null, worker: { version: "0", renderVersion: 1 } } as unknown),
  };
  return { d, waits, submitted };
}

async function timed<A>(e: Effect.Effect<A, FinError>): Promise<{ exit: Exit.Exit<A, FinError>; ms: number }> {
  const t0 = performance.now();
  const exit = await Effect.runPromiseExit(e);
  return { exit, ms: performance.now() - t0 };
}

const SLACK = 150;

for (const [name, run] of [
  ["media.look", (d: ReturnType<typeof deps>["d"]) => look(d as never, OWNER, { projectId: "p1", at: ["0"] })],
  ["media.probeDeep", (d: ReturnType<typeof deps>["d"]) => probeDeep(d as never, OWNER, { projectId: "p1", asset: "a1" })],
] as const) {
  test(`${name}: a slow capability answer leaves the job the rest of one deadline`, async () => {
    // 400 ms of capabilities + 150 ms of job: within 600 ms, so it answers.
    const ok = deps(400, 150);
    const fine = await timed(run(ok.d));
    expect(Exit.isSuccess(fine.exit)).toBe(true);
    expect(ok.waits).toHaveLength(1);
    expect(ok.waits[0]).toBeLessThanOrEqual(BUDGET - 400 + 20);
    // 400 ms + 400 ms: the job's wait gets the 200 ms left, and the call ends at the deadline
    // (not at 400 + 600 ms, the sum of both waits before).
    const slow = deps(400, 400);
    const late = await timed(run(slow.d));
    expect(Exit.isFailure(late.exit)).toBe(true);
    expect(late.ms).toBeLessThan(BUDGET + SLACK);
    expect(slow.waits[0]).toBeLessThanOrEqual(BUDGET - 400 + 20);
  });
}

test("media.look --no-wait: a capability answer past the deadline is not waited for", async () => {
  const s = deps(5_000, 0);
  const r = await timed(look(s.d as never, OWNER, { projectId: "p1", at: ["0"], wait: false }));
  expect(Exit.isSuccess(r.exit)).toBe(true);
  expect(r.ms).toBeLessThan(BUDGET + SLACK);
  // Submitted (unpinned, as after a failed ask), not waited for.
  expect(s.submitted).toEqual(["media.look"]);
  expect(s.waits).toEqual([]);
});

test("media.probeDeep: a capability answer past the deadline is WAIT_TIMEOUT, no job", async () => {
  const s = deps(5_000, 0);
  const r = await timed(probeDeep(s.d as never, OWNER, { projectId: "p1", asset: "a1" }));
  expect(r.ms).toBeLessThan(BUDGET + SLACK);
  expect(Exit.isFailure(r.exit) && JSON.stringify(r.exit.cause)).toContain("WAIT_TIMEOUT");
  expect(s.submitted).toEqual([]);
});
