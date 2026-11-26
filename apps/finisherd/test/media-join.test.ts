// A caller's request joining the server's running first-use job promotes it to utility QoS
// (spec 5 §6.2, Gitea #84): `join.ts` asks the engine to, whether or not the caller waits.
import type { JobView } from "@finisher/contracts";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import { systemJobs } from "../src/media/join.ts";

function fakeEngine(state: JobView["state"]) {
  const promoted: string[] = [];
  const view = { id: "j1", state } as JobView;
  const engine = {
    get: () => Effect.succeed(view),
    wait: () => Effect.succeed([{ ...view, state: "succeeded" } as JobView]),
    failQueued: () => Effect.succeed({ ...view, state: "failed" } as JobView),
    promote: (id: string) => void promoted.push(id),
  };
  return { engine, promoted };
}

const opts = (wait: boolean) => ({ wait, timeoutMs: 1000, fix: "", inCache: Effect.succeed(true) });

describe("join promotes", () => {
  for (const wait of [true, false]) {
    test(`a_running_system_job_is_promoted_wait_${wait}`, async () => {
      const { engine, promoted } = fakeEngine("running");
      const s = systemJobs(engine);
      s.note("k", "j1");
      await Effect.runPromise(s.join("k", opts(wait)));
      expect(promoted).toEqual(["j1"]);
    });
  }

  test("a_queued_system_job_is_taken_over_not_promoted", async () => {
    const { engine, promoted } = fakeEngine("queued");
    const s = systemJobs(engine);
    s.note("k", "j1");
    expect(await Effect.runPromise(s.join("k", opts(true)))).toEqual({ superseded: "j1" });
    expect(promoted).toEqual([]);
  });
});
