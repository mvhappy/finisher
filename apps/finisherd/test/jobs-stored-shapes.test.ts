// Stored job rows keep their shape (#571 review: stored shapes never change); the wire renames
// and types them as a view leaves the server. A `media.proxy` or `media.waveform` item result
// keeps the keys its worker stores (`decoder`, `size`, `levels`) and the job RPCs' answers name
// them `decoderName`, `dimensions`, `levelsTotal`; a value stored as a non-object (`params`,
// `result`, an error's `details`) leaves as `{value: x}`, which the view's schema encodes, and an
// error stored without details (`null`, as `fin-jobs`' `JobError` stores one) leaves with `{}`.
import { JobViewSchema, JobWatchEventSchema, JobsListOfViews, JobsListSuccess, JobsTargetSuccess } from "@finisher/contracts";
import { Effect, Schema, Stream } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { LOCAL } from "../src/principal.ts";
import { wireJson } from "../src/strict-errors.ts";
import { closeTestEngines, type TestEngine, testEngine } from "./support/jobs.ts";
import { A, rpc } from "./support/jobs-rpc.ts";

afterEach(() => closeTestEngines());

const FP = "fp1";

/** A finished `test.echo` job of project A whose row is then rewritten with `set` (column → stored JSON text). */
async function stored(t: TestEngine, set: Readonly<Record<string, string | null>>): Promise<string> {
  const v = await t.runJob("test.echo", { value: 1 }, { project: A });
  for (const [col, value] of Object.entries(set)) t.control.db.prepare(`UPDATE jobs SET ${col} = ? WHERE id = ?`).run(value, v.id);
  return v.id;
}

/** Every job RPC's answer for `id`, encoded as the wire carries it; each yields the job's encoded view. */
async function answers(t: TestEngine, id: string): Promise<Record<string, unknown>> {
  const local = rpc(t).as(LOCAL);
  const enc = <S extends Schema.Top>(s: S, v: unknown) => Schema.encodeUnknownSync(s as never)(v) as Record<string, unknown>;
  const get = enc(JobViewSchema, await local.ok("jobs.get", { job: id }));
  const list = enc(JobsListSuccess, await local.ok("jobs.list", {}));
  const wait = enc(JobsListOfViews, await local.ok("jobs.wait", { ids: [id] }));
  const [first] = await Effect.runPromise(Stream.runCollect(rpc(t).as(LOCAL).stream({ ids: [id] }).pipe(Stream.take(1))));
  const watch = enc(JobWatchEventSchema, first);
  // Pause and resume answer the same view shape (`JobsTargetSuccess`) for a job they act on.
  const target = enc(JobsTargetSuccess, { jobs: [await local.ok("jobs.get", { job: id })], dispatch: "running" });
  const views = { get, list: (list.jobs as unknown[]).find((j) => (j as { id: string }).id === id), wait: (wait.jobs as unknown[])[0], watch: watch.jobView, target: (target.jobs as unknown[])[0] };
  for (const [k, v] of Object.entries(views)) expect(v, k).toEqual(get);
  return get;
}

describe("stored item results keep their keys; the wire renames them", () => {
  test("a media.proxy row stored before and after #571 answers the same", async () => {
    const t = await testEngine();
    const item = { key: "k", decoder: "dav1d", size: { width: 960, height: 540 }, frames: 3 };
    const old = await stored(t, { kind: "media.proxy", result: JSON.stringify({ items: { [FP]: item } }) });
    // A row the pass's interim worker wrote with the wire's names reads the same.
    const interim = await stored(t, { kind: "media.proxy", result: JSON.stringify({ items: { [FP]: { key: "k", decoderName: "dav1d", dimensions: { width: 960, height: 540 }, frames: 3 } } }) });
    const a = await answers(t, old);
    expect(a.result).toEqual({ items: { [FP]: { key: "k", decoderName: "dav1d", dimensions: { width: 960, height: 540 }, frames: 3 } } });
    expect((await answers(t, interim)).result).toEqual(a.result);
    // The row itself is unchanged.
    const row = t.control.db.prepare("SELECT result FROM jobs WHERE id = ?").get(old) as { result: string };
    expect(JSON.parse(row.result)).toEqual({ items: { [FP]: item } });
  });

  test("a media.waveform row answers levelsTotal; other kinds' results are not renamed", async () => {
    const t = await testEngine();
    const wave = await stored(t, { kind: "media.waveform", result: JSON.stringify({ items: { [FP]: { key: "k", levels: 5, frames: 9 } } }) });
    expect((await answers(t, wave)).result).toEqual({ items: { [FP]: { key: "k", levelsTotal: 5, frames: 9 } } });
    const other = await stored(t, { result: JSON.stringify({ items: { [FP]: { decoder: "x", levels: 5 } } }) });
    expect((await answers(t, other)).result).toEqual({ items: { [FP]: { decoder: "x", levels: 5 } } });
  });

  test("a cancelled job's cancel answers its view with the renamed result", async () => {
    const t = await testEngine();
    const id = await stored(t, { kind: "media.proxy", state: "cancelled", result: JSON.stringify({ items: { [FP]: { decoder: "d", size: { width: 1, height: 1 } } } }) });
    const v = Schema.encodeUnknownSync(JobViewSchema)(await rpc(t).as(LOCAL).ok("jobs.cancel", { job: id })) as { result?: unknown };
    expect(v.result).toEqual({ items: { [FP]: { decoderName: "d", dimensions: { width: 1, height: 1 } } } });
  });

  test("decoding a wire view gives the stored keys back", () => {
    const wire = { id: "j", kind: "media.waveform", kindVersion: 1, family: "media", params: {}, owner: { kind: "local", id: "local" }, priority: "normal", state: "succeeded", attempts: 1, maxAttempts: 1, warm: false, createdAt: 1, result: { items: { [FP]: { levelsTotal: 5 } } } };
    expect(Schema.decodeUnknownSync(JobViewSchema)(wire).result).toEqual({ items: { [FP]: { levels: 5 } } });
  });
});

describe("a stored non-object value is wrapped as {value: x}, an error's missing details as {}", () => {
  for (const [name, set, want] of [
    ["result \"x\"", { result: '"x"' }, { result: { value: "x" } }],
    ["result [1]", { result: "[1]" }, { result: { value: [1] } }],
    ["result 3", { result: "3" }, { result: { value: 3 } }],
    ["params null", { params: "null" }, { params: { value: null } }],
    ["error.details null", { error: JSON.stringify({ code: "JOB_FAILED", message: "m", details: null }) }, { error: { code: "JOB_FAILED", message: "m", details: {} } }],
    ["error without details", { error: JSON.stringify({ code: "JOB_FAILED", message: "m" }) }, { error: { code: "JOB_FAILED", message: "m", details: {} } }],
    ["error.details \"s\"", { error: JSON.stringify({ code: "JOB_FAILED", message: "m", details: "s" }) }, { error: { code: "JOB_FAILED", message: "m", details: { value: "s" } } }],
  ] as const) {
    test(`${name}: jobs.get, a jobs.list page and a jobs.watch element encode`, async () => {
      const t = await testEngine();
      const id = await stored(t, set);
      expect(await answers(t, id)).toMatchObject(want);
    });
  }

  test("an item error stored with non-object details encodes", async () => {
    const t = await testEngine();
    const id = await stored(t, {});
    t.control.db.prepare("INSERT INTO job_items (jobId, item, error) VALUES (?, ?, ?)").run(id, "i1", JSON.stringify({ code: "E", message: "m", details: 7 }));
    expect((await answers(t, id)).itemErrors).toEqual([{ item: "i1", error: { code: "E", message: "m", details: { value: 7 } } }]);
  });

  test("an error stored without details keeps null in its row and answers {}", async () => {
    const t = await testEngine();
    const text = JSON.stringify({ code: "JOB_FAILED", message: "m", details: null });
    const id = await stored(t, { error: text });
    expect((await answers(t, id)).error).toEqual({ code: "JOB_FAILED", message: "m", details: {} });
    const row = t.control.db.prepare("SELECT error FROM jobs WHERE id = ?").get(id) as { error: string };
    expect(row.error).toBe(text);
  });
});

// #323 Task 3b: the class is stamped on the wire only; a row, and the view read from it, never carry it.
describe("a stored job error has no class; its wire answer does", () => {
  test("the row and the view are as stored, the text the wire carries is stamped", async () => {
    const t = await testEngine();
    const text = JSON.stringify({ code: "WORKER_CRASHED", message: "m", details: {} });
    const id = await stored(t, { error: text });
    t.control.db.prepare("INSERT INTO job_items (jobId, item, error) VALUES (?, ?, ?)").run(id, "i1", JSON.stringify({ code: "CONFLICT", message: "m", details: {} }));
    const view = await answers(t, id);
    expect(view.error).not.toHaveProperty("class");
    expect(view.itemErrors).toEqual([{ item: "i1", error: { code: "CONFLICT", message: "m", details: {} } }]);
    const frame = { _tag: "Exit", requestId: "1", exit: { _tag: "Success", value: view } };
    const wire = JSON.parse(wireJson(frame)) as { exit: { value: { error: unknown; itemErrors: unknown } } };
    expect(wire.exit.value.error).toEqual({ code: "WORKER_CRASHED", message: "m", details: {}, class: "conflict" });
    expect(wire.exit.value.itemErrors).toEqual([{ item: "i1", error: { code: "CONFLICT", message: "m", details: {}, class: "conflict" } }]);
    // Writing it did not touch the row or the view.
    expect(view.error).not.toHaveProperty("class");
    expect((t.control.db.prepare("SELECT error FROM jobs WHERE id = ?").get(id) as { error: string }).error).toBe(text);
  });
});
