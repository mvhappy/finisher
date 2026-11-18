// Readiness audit CTRL-J4: a worker's (or plugin's) item reports are bounded. An item outside
// the job's batch is refused (`itemUnknown`), a job records at most `MAX_JOB_ITEMS` items and
// `MAX_JOB_ITEM_BYTES` of outcomes (each at most `MAX_ITEM_BYTES`), a repeated report is
// dropped, and an item event is published from a view read once per attempt, not per report.
import { statSync } from "node:fs";
import { join } from "node:path";
import type { Hello, HostMsg, WorkerMsg } from "@finisher/core-types";
import { afterEach, describe, expect, test, vi } from "vitest";
import { MAX_ITEM_BYTES, MAX_JOB_ITEM_BYTES, MAX_JOB_ITEMS } from "../../src/jobs/attempt.ts";
import { JobStore } from "../../src/jobs/store.ts";
import { FakeHost } from "../support/fake-host.ts";
import { closeTestEngines, testEngine } from "../support/jobs.ts";

afterEach(async () => {
  vi.restoreAllMocks();
  await closeTestEngines();
});

const hello = (kind: string): Hello => ({ v: 1, minor: 0, role: "worker", family: "test", kinds: [{ kind, version: 1 }], warm: false, pid: 1 });

/** A worker of `kind` that, on `start`, sends `msgs(job)` while it lives, then answers and exits. */
function worker(kind: string, msgs: (job: string) => Iterable<WorkerMsg>): FakeHost {
  const fake = new FakeHost((host, proc) => host.emit({ type: "hello", proc, hello: hello(kind) }));
  fake.onSend = (host, proc, msg: HostMsg) => {
    if (msg.t !== "start") return;
    const job = msg.job.id;
    for (const m of msgs(job)) {
      if (!host.alive(proc)) return;
      host.emit({ type: "message", proc, msg: m });
    }
    if (!host.alive(proc)) return;
    host.emit({ type: "message", proc, msg: { t: "result", job, value: {} } });
    host.exit(proc, { reason: "exited", code: 0 });
  };
  return fake;
}

const ONE_SHOT = { priority: "interactive", maxAttempts: 1 } as const;

function itemRows(t: { jobs: JobStore }, id: string): number {
  return t.jobs.items(id).size;
}

describe("CTRL-J4: item reports are bounded", () => {
  test("an_item_outside_the_batch_is_refused", async () => {
    const fake = worker("test.crash", (job) => [
      { t: "item", job, item: "a", value: 1 },
      { t: "item", job, item: "z", value: 2 },
    ]);
    const t = await testEngine({ jobHost: fake.factory });
    const v = await t.runJob("test.crash", { items: ["a", "b"], how: "exit" }, ONE_SHOT);
    expect(v).toMatchObject({ state: "failed", error: { code: "WORKER_CRASHED", details: { protocol: "itemUnknown", item: "z" } } });
    expect([...t.jobs.items(v.id).keys()]).toEqual(["a"]);
    expect(t.events.filter((e) => e.type === "item").map((e) => (e as { item: string }).item)).toEqual(["a"]);
  });

  test("a_begin_outside_the_batch_is_refused", async () => {
    const fake = worker("test.crash", (job) => [{ t: "begin", job, item: "nope" }]);
    const t = await testEngine({ jobHost: fake.factory });
    const v = await t.runJob("test.crash", { items: ["a"], how: "exit" }, ONE_SHOT);
    expect(v).toMatchObject({ state: "failed", error: { code: "WORKER_CRASHED", details: { protocol: "itemUnknown", item: "nope" } } });
  });

  test("an_item_error_outside_the_batch_is_refused", async () => {
    const fake = new FakeHost((host, proc) => host.emit({ type: "hello", proc, hello: hello("test.crash") }));
    fake.onSend = (host, proc, msg) => {
      if (msg.t !== "start") return;
      const job = msg.job.id;
      const error = { code: "MEDIA_DECODE", message: "bad", retry: "never" as const };
      host.emit({ type: "message", proc, msg: { t: "error", job, error, itemErrors: [{ item: "elsewhere", error }] } });
      host.exit(proc, { reason: "exited", code: 1 });
    };
    const t = await testEngine({ jobHost: fake.factory });
    const v = await t.runJob("test.crash", { items: ["a"], how: "exit" }, ONE_SHOT);
    expect(v).toMatchObject({ state: "failed", error: { code: "WORKER_CRASHED", details: { protocol: "itemUnknown" } } });
    expect(itemRows(t, v.id)).toBe(0);
  });

  test("a_repeated_item_is_recorded_and_published_once", async () => {
    const fake = worker("test.crash", (job) => Array.from({ length: 50 }, () => ({ t: "item" as const, job, item: "a", value: 1 })));
    const t = await testEngine({ jobHost: fake.factory });
    const v = await t.runJob("test.crash", { items: ["a"], how: "exit" }, ONE_SHOT);
    expect(v.state).toBe("succeeded");
    expect(t.events.filter((e) => e.type === "item")).toHaveLength(1);
  });

  // The DoS repro: a worker (or a plugin's) floods distinct items with large values.
  test("an_item_flood_is_cut_at_the_item_limit", async () => {
    const fake = worker("test.echo", function* (job) {
      for (let i = 0; i <= MAX_JOB_ITEMS + 10; i++) yield { t: "item", job, item: `i${i}`, value: i };
    });
    const t = await testEngine({ jobHost: fake.factory });
    const v = await t.runJob("test.echo", { value: 1 }, ONE_SHOT);
    expect(v).toMatchObject({ state: "failed", error: { code: "WORKER_CRASHED", details: { protocol: "itemLimit", limit: MAX_JOB_ITEMS } } });
    expect(itemRows(t, v.id)).toBe(MAX_JOB_ITEMS);
  });

  test("an_oversized_item_value_is_refused", async () => {
    const fake = worker("test.echo", (job) => [{ t: "item", job, item: "big", value: "x".repeat(MAX_ITEM_BYTES) }]);
    const t = await testEngine({ jobHost: fake.factory });
    const v = await t.runJob("test.echo", { value: 1 }, ONE_SHOT);
    expect(v).toMatchObject({ state: "failed", error: { code: "WORKER_CRASHED", details: { protocol: "itemTooLarge", limit: MAX_ITEM_BYTES } } });
    expect(itemRows(t, v.id)).toBe(0);
  });

  test("a_jobs_item_bytes_are_bounded_and_control_db_growth_with_them", async () => {
    const value = "v".repeat(MAX_ITEM_BYTES - 100);
    const n = Math.ceil(MAX_JOB_ITEM_BYTES / value.length) + 20;
    const fake = worker("test.echo", function* (job) {
      for (let i = 0; i < n; i++) yield { t: "item", job, item: `i${i}`, value };
    });
    const t = await testEngine({ jobHost: fake.factory });
    const db = join(t.serverData, "control.db");
    const size = (): number => statSync(db).size + (statSync(`${db}-wal`, { throwIfNoEntry: false })?.size ?? 0);
    const before = size();
    const v = await t.runJob("test.echo", { value: 1 }, ONE_SHOT);
    expect(v).toMatchObject({ state: "failed", error: { code: "WORKER_CRASHED", details: { protocol: "itemTooLarge", limit: MAX_JOB_ITEM_BYTES } } });
    const stored = [...t.jobs.items(v.id).values()].reduce((s, o) => s + JSON.stringify("value" in o ? o.value : null).length, 0);
    expect(stored).toBeLessThanOrEqual(MAX_JOB_ITEM_BYTES);
    // The database grows by about what the job stored (pages, WAL frames, index), never by what was sent.
    expect(size() - before).toBeLessThan(3 * MAX_JOB_ITEM_BYTES);
  });

  test("a_refusal_in_a_batch_kind_fails_at_once_with_its_details", async () => {
    // audit-p review S2: a refusal is the same on every try, so a cold batch job fails at once
    // with the refusal's details: no retry, no isolation run, no `POISON_ITEM`.
    const big = "x".repeat(70 * 1024);
    const fake = worker("test.crash", (job) => [{ t: "item", job, item: "a", value: big }]);
    const t = await testEngine({ jobHost: fake.factory });
    const v = await t.runJob("test.crash", { items: ["a", "b"], how: "exit" });
    expect(v).toMatchObject({
      state: "failed",
      attempts: 1,
      error: { code: "WORKER_CRASHED", details: { protocol: "itemTooLarge", scope: "item", limit: MAX_ITEM_BYTES, bytes: big.length + 2 } },
    });
    expect(v.priority).not.toBe("interactive");
    expect(fake.sent.filter((s) => s.msg.t === "start")).toHaveLength(1);
    expect([...t.jobs.items(v.id).keys()]).toEqual([]);
    expect(t.events.some((e) => e.type === "item")).toBe(false);
  });

  test("item_events_read_the_job_once_per_attempt", async () => {
    const n = 2000;
    const fake = worker("test.echo", function* (job) {
      for (let i = 0; i < n; i++) yield { t: "item", job, item: `i${i}`, error: { code: "MEDIA_DECODE", message: "bad", retry: "never" } };
    });
    const t = await testEngine({ jobHost: fake.factory });
    const reads = vi.spyOn(JobStore.prototype, "row");
    const v = await t.runJob("test.echo", { value: 1 }, ONE_SHOT);
    expect(v.state).toBe("succeeded");
    const items = t.events.filter((e) => e.type === "item");
    expect(items).toHaveLength(n);
    expect(items.every((e) => e.job.id === v.id && e.job.state === "running")).toBe(true);
    // A handful of reads per attempt (dispatch, transitions), not one per report.
    expect(reads.mock.calls.filter(([id]) => id === v.id).length).toBeLessThan(50);
  });
});
