// Shared patch page reads (#346, `sharedPage` in `src/patch-stream.ts`): subscribers in step share a
// read in flight; one that joins a read started before its call uses it only when it holds patches
// at exactly its generation, else it reads again; a live read reaches only the rev it needs.
import type { Engine } from "@finisher/fin-node";
import { describe, expect, test } from "vitest";
import { sharedPage } from "../src/patch-stream.ts";

const g = (n?: number) => (n === undefined ? { incarnation: "i" } : { incarnation: "i", n });

/** A fake engine: each call is counted and held until `release()`; the answer is `answer(after, limit)`. */
function fake(answer: (after: number, limit: number) => { generation: { incarnation: string; n: number }; patches: unknown[] } | Error) {
  const calls: Array<{ after: number; limit: number }> = [];
  let releases: Array<() => void> = [];
  const engine = {
    patchesPageAt: (_branch: string, after: number, limit?: number) => {
      calls.push({ after, limit: limit ?? -1 });
      return new Promise<string>((resolve, reject) => {
        releases.push(() => {
          const a = answer(after, limit ?? -1);
          if (a instanceof Error) reject(a);
          else resolve(JSON.stringify(a));
        });
      });
    },
  } as unknown as Engine;
  const release = async () => {
    const now = releases;
    releases = [];
    for (const r of now) r();
    await new Promise((r) => setTimeout(r, 0));
  };
  return { engine, calls, release };
}

const page = (n: number, patches: number) => ({ generation: { incarnation: "i", n }, patches: Array.from({ length: patches }, (_, i) => ({ rev: i + 1 })) });

describe("sharedPage", () => {
  test("subscribers in step share one read", async () => {
    const f = fake(() => page(0, 2));
    const a = sharedPage(f.engine, "main", 0, { generation: g(0) });
    const b = sharedPage(f.engine, "main", 0, { generation: g(0) });
    await f.release();
    expect(await a).toBe(await b);
    expect(f.calls).toHaveLength(1);
  });

  test("an empty joined page, read before the target existed, is read again and brings the rev", async () => {
    let head = 0;
    const f = fake(() => page(0, head));
    const a = sharedPage(f.engine, "main", 0, { generation: g(0) });
    const b = sharedPage(f.engine, "main", 0, { generation: g(0), to: 1 });
    head = 1; // rev 1 is committed after A's read started
    await f.release(); // A's read answers (with rev 1 here, but B may not rely on it either way)
    await f.release(); // B's own read
    expect(JSON.parse(await b).patches).toHaveLength(1);
    expect(JSON.parse(await a).patches).toHaveLength(1);
  });

  test("a page at another generation, or for a subscriber without an exact generation, is read again", async () => {
    const f = fake(() => page(1, 1));
    const a = sharedPage(f.engine, "main", 0, { generation: g(1) });
    const other = sharedPage(f.engine, "main", 0, { generation: g(0) });
    const loose = sharedPage(f.engine, "main", 0, { generation: g() });
    await f.release();
    await f.release();
    await Promise.all([a, other, loose]);
    // A's read, then one read of their own for the other two (they may share it).
    expect(f.calls.length).toBeGreaterThanOrEqual(2);
    expect(f.calls.length).toBeLessThanOrEqual(3);
  });

  test("a joined read that fails leads to a read of its own", async () => {
    let fail = true;
    const f = fake(() => (fail ? new Error("busy") : page(0, 1)));
    const a = sharedPage(f.engine, "main", 0, { generation: g(0) });
    const b = sharedPage(f.engine, "main", 0, { generation: g(0) });
    a.catch(() => undefined);
    await f.release();
    fail = false;
    await f.release();
    await expect(a).rejects.toThrow("busy");
    expect(JSON.parse(await b).patches).toHaveLength(1);
    expect(f.calls).toHaveLength(2);
  });

  test("a live read reaches only the rev it needs", async () => {
    const f = fake(() => page(0, 1));
    const a = sharedPage(f.engine, "main", 9, { generation: g(0), to: 10 });
    const b = sharedPage(f.engine, "main", 9, { generation: g(0), to: 2_000 });
    const c = sharedPage(f.engine, "main", 9, { generation: g(0) });
    await f.release();
    await Promise.all([a, b, c]);
    // The last two ask the same page (limit 256): they share it.
    expect(f.calls.map((x) => x.limit)).toEqual([1, 256]);
  });
});
