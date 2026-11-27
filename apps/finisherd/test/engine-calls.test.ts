// Production engine calls go through the registry's `on` (readiness audit NODE-5): never
// `engineOf`, which skips call accounting, the reopen retry and eviction; and a lineage is read a
// page at a time.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { dropsOf, RECORDS_PAGE } from "../src/reviews/plan.ts";

const SRC = join(import.meta.dirname, "..", "src");

function sources(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name);
    return statSync(p).isDirectory() ? sources(p) : p.endsWith(".ts") ? [p] : [];
  });
}

const rec = (rev: number, drop: boolean): CommittedTx =>
  ({ rev, tx: { txId: `t${rev}`, branch: "main" }, bindings: {}, ...(drop ? { link: { kind: "drop", drops: [`o${rev}`] } } : {}) }) as unknown as CommittedTx;

/** A registry `on` over a lineage of `n` records (every third a drop), recording each read. */
function fakeOn(n: number, generations: (call: number) => number = () => 0, busy = 0) {
  const reads: Array<{ after: number; limit: number | undefined }> = [];
  const engine = {
    opsSinceAt: async (_b: string, after: number, limit?: number) => {
      reads.push({ after, limit });
      if (busy > 0) {
        busy -= 1;
        throw finError("ENGINE_BUSY", "a long call has the project", { operation: "rebuild", sinceMs: 0 });
      }
      const ops = Array.from({ length: Math.max(0, Math.min(limit ?? n, n - after)) }, (_, i) => rec(after + i + 1, (after + i + 1) % 3 === 0));
      return JSON.stringify({ generation: { incarnation: "i", n: generations(reads.length) }, ops });
    },
  };
  const on = <A>(_p: string, f: (e: never) => Promise<string>): Effect.Effect<A, FinError> =>
    Effect.tryPromise({ try: async () => JSON.parse(await f(engine as never)) as A, catch: (e) => e as FinError });
  return { on, reads };
}

describe("engine calls (NODE-5)", () => {
  test("no production module calls engineOf", () => {
    const callers = sources(SRC).filter((p) => !p.endsWith(join("src", "projects.ts")) && /\.engineOf\(/.test(readFileSync(p, "utf8")));
    expect(callers).toEqual([]);
  });

  test("a lineage's drop records are read a page at a time, only the drops kept", async () => {
    const n = RECORDS_PAGE * 2 + 7;
    const f = fakeOn(n);
    const drops = await Effect.runPromise(dropsOf({ on: f.on as never }, "p", "main"));
    expect(drops.map((d) => d.rev)).toEqual(Array.from({ length: Math.floor(n / 3) }, (_, i) => (i + 1) * 3));
    expect(f.reads.every((r) => r.limit === RECORDS_PAGE)).toBe(true);
    expect(f.reads.map((r) => r.after)).toEqual([0, RECORDS_PAGE, RECORDS_PAGE * 2, n]);
  });

  test("a rewind between pages reads the lineage again; one that keeps changing is HISTORY_REWOUND", async () => {
    const once = fakeOn(RECORDS_PAGE + 1, (call) => (call >= 2 ? 1 : 0));
    const drops = await Effect.runPromise(dropsOf({ on: once.on as never }, "p", "main"));
    expect(drops.length).toBe(Math.floor((RECORDS_PAGE + 1) / 3));
    expect(once.reads[0]!.after).toBe(0);
    expect(once.reads.filter((r) => r.after === 0)).toHaveLength(2);
    const always = fakeOn(RECORDS_PAGE + 1, (call) => call);
    const e = await Effect.runPromise(Effect.flip(dropsOf({ on: always.on as never }, "p", "main")));
    expect(e.code).toBe("HISTORY_REWOUND");
  });

  test("a lineage read answered ENGINE_BUSY once is read again (NODE-3 review)", async () => {
    const f = fakeOn(10, () => 0, 1);
    const drops = await Effect.runPromise(dropsOf({ on: f.on as never }, "p", "main"));
    expect(drops.map((d) => d.rev)).toEqual([3, 6, 9]);
    expect(f.reads[0]!.after).toBe(0);
    expect(f.reads[1]!.after).toBe(0);
  });
});
