// Re-derivation's failures (#360, control-plane spec §8.1): a step failing for one branch warns and
// the pass goes on; REVIEW_LIMIT ends it; the ids already made are always answered, the source mark
// is released, and the service's `opened` never rejects. Over a fake workflow (engine, planner and
// store are stubs; the marks are the real ones).
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ReviewItem } from "@finisher/contracts";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import { openControlStore } from "../src/control/db.ts";
import { finError } from "../src/errors.ts";
import { SourceMarks } from "../src/reviews/marks.ts";
import type { ReviewEngine } from "../src/reviews/plan.ts";
import { rederive } from "../src/reviews/rederive.ts";
import { startReviews } from "../src/reviews/service.ts";
import type { ReviewWorkflow } from "../src/reviews/workflow.ts";

const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";

interface Opts {
  readonly branches: number;
  /** Plan calls that fail, by branch id: a typed failure or a defect. */
  readonly planFails?: Record<string, "fail" | "defect">;
  /** Opens that throw: the n-th (1-based) open throws this. */
  readonly openThrows?: Record<number, () => never>;
  /** `list` throws from this call on (1-based). */
  readonly listThrowsFrom?: number;
  /** `remember` throws. */
  readonly rememberThrows?: boolean;
}

function fake(o: Opts) {
  const branches = Array.from({ length: o.branches }, (_, i) => ({ id: `b${i + 1}`, name: `w${i + 1}`, state: "active", parent: "main", author: "agent:x" }));
  const items: ReviewItem[] = [];
  const warnings: string[] = [];
  const planCalls: string[] = [];
  let opens = 0;
  let lists = 0;
  const marks = new SourceMarks();
  const w = {
    engine: { branches: () => Effect.succeed(branches) },
    marks,
    warn: (m: string) => void warnings.push(m),
    clock: () => 1,
    store: {
      list: () => {
        lists++;
        if (o.listThrowsFrom !== undefined && lists >= o.listThrowsFrom) throw new Error("sqlite is locked");
        return items;
      },
      open: (req: { source: string; target: string }) => {
        opens++;
        o.openThrows?.[opens]?.();
        const item = { id: `i${opens}`, state: "open", kind: "branchReview", source: req.source, target: req.target } as unknown as ReviewItem;
        items.push(item);
        return item;
      },
    },
    planner: {
      now: (_p: string, id: string) => {
        planCalls.push(id);
        const f = o.planFails?.[id];
        if (f === "defect") return Effect.sync(() => { throw new Error("plan blew up"); });
        if (f === "fail") return Effect.fail(finError("INTERNAL", "plan failed"));
        return Effect.succeed({ sourceHead: { seq: 1 }, targetHead: { seq: 1 }, entries: [{ branch: id, status: "pending", origin: `o-${id}` }] });
      },
      scope: () => ({ origins: new Set<string>(), whole: true }),
      remember: () => {
        if (o.rememberThrows === true) throw new Error("cache broke");
      },
    },
  };
  return { w: w as unknown as ReviewWorkflow, warnings, planCalls, marks, items };
}

const limit = () => {
  throw finError("REVIEW_LIMIT", "the project already has 200 open review items", { projectId: "p1", max: 200 });
};

describe("re-derivation failures (#360)", () => {
  test("review_limit_at_the_third_branch_answers_the_two_made_and_stops", async () => {
    const f = fake({ branches: 5, openThrows: { 3: limit } });
    const made = await Effect.runPromise(rederive(f.w, P));
    expect(made).toEqual(["i1", "i2"]);
    expect(f.warnings).toHaveLength(1);
    expect(f.warnings[0]).toContain("b3");
    expect(f.planCalls).toEqual(["b1", "b2", "b3"]);
    expect(f.marks.held(P, "b3")).toBe(false);
  });

  test("a_defect_or_failure_in_one_branch_leaves_the_later_ones_their_items", async () => {
    const f = fake({ branches: 4, planFails: { b1: "defect", b3: "fail" } });
    const made = await Effect.runPromise(rederive(f.w, P));
    expect(made).toEqual(["i1", "i2"]);
    expect(f.items.map((i) => i.source)).toEqual(["b2", "b4"]);
    expect(f.warnings).toHaveLength(2);
    expect(f.warnings[0]).toContain("b1");
    expect(f.warnings[1]).toContain("b3");
    for (const id of ["b1", "b2", "b3", "b4"]) expect(f.marks.held(P, id)).toBe(false);
  });

  test("a_throwing_open_is_a_warning_and_the_mark_is_released", async () => {
    const f = fake({ branches: 2, openThrows: { 1: () => { throw new Error("disk full"); } } });
    expect(await Effect.runPromise(rederive(f.w, P))).toEqual(["i2"]);
    expect(f.warnings).toHaveLength(1);
    expect(f.marks.held(P, "b1")).toBe(false);
  });

  test("a_remember_failing_after_the_open_still_answers_the_item", async () => {
    const f = fake({ branches: 2, rememberThrows: true });
    expect(await Effect.runPromise(rederive(f.w, P))).toEqual(["i1", "i2"]);
    expect(f.warnings).toHaveLength(2);
    expect(f.marks.held(P, "b1")).toBe(false);
  });

  test("an_item_opened_during_the_plan_is_not_doubled", async () => {
    const f = fake({ branches: 1 });
    const now = f.w.planner.now.bind(f.w.planner);
    // Another request opens the pair's author-less item while the branch is planned.
    (f.w.planner as { now: unknown }).now = (p: string, id: string, t: string) =>
      Effect.tap(now(p, id, t), () => Effect.sync(() => void f.w.store.open({ source: id, target: t } as never)));
    expect(await Effect.runPromise(rederive(f.w, P))).toEqual([]);
    expect(f.items).toHaveLength(1);
  });

  test("a_read_throwing_after_one_item_answers_that_item", async () => {
    // Calls: header(b1) 1, after-plan(b1) 2, header(b2) 3 throws, outside any branch body.
    const f = fake({ branches: 3, listThrowsFrom: 3 });
    const made = await Effect.runPromise(rederive(f.w, P));
    expect(made).toEqual(["i1"]);
    expect(f.warnings).toHaveLength(1);
    expect(f.marks.held(P, "b1")).toBe(false);
  });

  test("a_read_throwing_inside_a_branch_body_is_that_branchs_warning", async () => {
    const f = fake({ branches: 2, listThrowsFrom: 4 });
    // header(b1) 1, after-plan(b1) 2, header(b2) 3, after-plan(b2) 4 throws: b2 only.
    expect(await Effect.runPromise(rederive(f.w, P))).toEqual(["i1"]);
    expect(f.warnings).toHaveLength(1);
    expect(f.marks.held(P, "b2")).toBe(false);
  });

  test("opened_never_rejects", async () => {
    const root = mkdtempSync(join(tmpdir(), "finisherd-rederive-fail-"));
    mkdirSync(join(root, "control"), { recursive: true });
    const control = openControlStore(join(root, "control"), { serverId: "sid-1", checkpoint: false });
    const unhandled: unknown[] = [];
    const on = (e: unknown) => void unhandled.push(e);
    process.on("unhandledRejection", on);
    try {
      // An interruption passes rederive's catches: only the service's handler keeps `opened` from rejecting.
      const engine = { branches: () => Effect.interrupt } as unknown as ReviewEngine;
      const { opened } = startReviews(control, { engine });
      expect(opened(P)).toBeUndefined();
      await new Promise((r) => setTimeout(r, 50));
      expect(unhandled).toEqual([]);
    } finally {
      process.off("unhandledRejection", on);
      await control.close();
      rmSync(root, { recursive: true, force: true });
    }
  });
});
