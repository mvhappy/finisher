// The commit hook's first-use runs, coalesced per (project, branch) (readiness audit NODE-4).
import { describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { coalesced } from "../src/media/coalesce.ts";

const tick = () => new Promise((res) => setTimeout(res, 0));

describe("coalesced first-use runs (NODE-4)", () => {
  test("a burst on one branch is one run; ids that arrive while it runs go into the next", async () => {
    const runs: Array<[string, string, string[]]> = [];
    const release = new Map<string, () => void>();
    const c = coalesced((p, b, ids) => {
      runs.push([p, b, [...ids]]);
      return new Promise<void>((res) => void release.set(b, res));
    });
    c.add("p1", "main", ["a1"]);
    c.add("p1", "main", ["a2", "a1"]);
    c.add("p1", "br7", ["a3"]);
    c.add("p1", "main", []);
    await tick();
    expect(runs).toEqual([
      ["p1", "main", ["a1", "a2"]],
      ["p1", "br7", ["a3"]],
    ]);
    // While main's run reads, more ids for it wait for the next run.
    c.add("p1", "main", ["a4"]);
    c.add("p1", "main", ["a5"]);
    await tick();
    expect(runs).toHaveLength(2);
    release.get("main")!();
    await tick();
    expect(runs.slice(2)).toEqual([["p1", "main", ["a4", "a5"]]]);
  });

  test("a failed run does not stop the next one", async () => {
    const runs: string[][] = [];
    const c = coalesced(async (_p, _b, ids) => {
      runs.push([...ids]);
      if (runs.length === 1) throw new Error("boom");
    });
    c.add("p1", "main", ["a1"]);
    await tick();
    c.add("p1", "main", ["a2"]);
    await tick();
    expect(runs).toEqual([["a1"], ["a2"]]);
  });

  test("a run that still meets ENGINE_BUSY keeps its ids for the next run; another failure drops them", async () => {
    const runs: string[][] = [];
    let busy = 1;
    const c = coalesced(
      async (_p, _b, ids) => {
        runs.push([...ids]);
        if (busy-- > 0) throw finError("ENGINE_BUSY", "a long call has the project", { operation: "rebuild", sinceMs: 0 });
      },
      { requeueMs: 20 },
    );
    c.add("p1", "main", ["a1"]);
    await tick();
    expect(runs).toEqual([["a1"]]);
    // Requeued: the next commit's ids join them, or the tick runs them alone.
    c.add("p1", "main", ["a2"]);
    await tick();
    expect(runs).toEqual([["a1"], ["a1", "a2"]]);
    // Not busy: dropped, as before.
    const dropped: string[][] = [];
    const d = coalesced(async (_p, _b, ids) => {
      dropped.push([...ids]);
      throw finError("PROJECT_NOT_FOUND", "gone");
    }, { requeueMs: 20 });
    d.add("p1", "main", ["a1"]);
    await new Promise((res) => setTimeout(res, 80));
    expect(dropped).toEqual([["a1"]]);
  });

  test("ids requeued after ENGINE_BUSY run on the tick without a further commit", async () => {
    const runs: string[][] = [];
    let busy = 1;
    const c = coalesced(
      async (_p, _b, ids) => {
        runs.push([...ids]);
        if (busy-- > 0) throw finError("ENGINE_BUSY", "a long call has the project", { operation: "rebuild", sinceMs: 0 });
      },
      { requeueMs: 20 },
    );
    c.add("p1", "main", ["a1"]);
    await new Promise((res) => setTimeout(res, 80));
    expect(runs).toEqual([["a1"], ["a1"]]);
  });
});
