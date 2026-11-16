// A job's idempotency key is bound to its scope (readiness audit CTRL-J3, owner decision D3):
// principal + project + branch + kind + kind version + params hash. The same key with another
// scope answers `IDEM_KEY_REUSED`; the same key with the same scope replays the job it made,
// whatever state that job is in (a caller who wants a rerun sends a new key).
import { afterEach, describe, expect, test } from "vitest";
import { idemScope } from "../../src/jobs/idem-scope.ts";
import { closeTestEngines, failure, OWNER, testEngine } from "../support/jobs.ts";

afterEach(closeTestEngines);

describe("jobs.submit idempotency scope (CTRL-J3)", () => {
  test("the same key with other params answers IDEM_KEY_REUSED, naming the job that holds it", async () => {
    const t = await testEngine();
    const a = await t.submit("test.sleep", { ms: 1 }, { idemKey: "k1" });
    const e = await failure(t.engine.submit(OWNER, { kind: "test.sleep", params: { ms: 2 }, idemKey: "k1" }));
    expect(e.code).toBe("IDEM_KEY_REUSED");
    expect(e.details).toEqual({ idemKey: "k1", jobId: a.id });
    expect(e.fix).toContain("new --idem-key");
    expect(t.jobs.list().jobs).toHaveLength(1);
  });

  test("the same key with another kind or project answers IDEM_KEY_REUSED", async () => {
    const t = await testEngine();
    await t.submit("test.sleep", { ms: 1 }, { idemKey: "k1" });
    expect((await failure(t.engine.submit(OWNER, { kind: "test.echo", params: { value: 1 }, idemKey: "k1" }))).code).toBe("IDEM_KEY_REUSED");
    expect((await failure(t.engine.submit(OWNER, { kind: "test.sleep", params: { ms: 1 }, project: "p-other", idemKey: "k1" }))).code).toBe("IDEM_KEY_REUSED");
  });

  test("the same key and scope replays the job, even a failed one; key order in params does not matter", async () => {
    const t = await testEngine();
    const failed = await t.runJob("test.fail", { code: "BOOM", failUntil: 99 }, { idemKey: "f1", maxAttempts: 1 });
    expect(failed.state).toBe("failed");
    const again = await t.submit("test.fail", { failUntil: 99, code: "BOOM" }, { idemKey: "f1", maxAttempts: 1 });
    expect(again.id).toBe(failed.id);
    expect(again.state).toBe("failed");
  });

  test("a row written before jobs 0005 (no stored scope) is compared by its columns", async () => {
    const t = await testEngine();
    const a = await t.submit("test.sleep", { ms: 1 }, { idemKey: "old" });
    t.control.db.prepare("UPDATE jobs SET idemScope = NULL WHERE id = ?").run(a.id);
    expect((await t.submit("test.sleep", { ms: 1 }, { idemKey: "old" })).id).toBe(a.id);
    expect((await failure(t.engine.submit(OWNER, { kind: "test.sleep", params: { ms: 5 }, idemKey: "old" }))).code).toBe("IDEM_KEY_REUSED");
  });

  test("the scope hash covers every member and ignores key order", () => {
    const base = { owner: OWNER, kind: "k", kindVersion: 1, params: { a: 1, b: [1, 2] } } as const;
    const h = idemScope(base);
    expect(h).toMatch(/^[0-9a-f]{64}$/);
    expect(idemScope({ ...base, params: { b: [1, 2], a: 1 } })).toBe(h);
    for (const other of [
      { ...base, owner: { kind: "credential", id: "c" } },
      { ...base, kind: "k2" },
      { ...base, kindVersion: 2 },
      { ...base, params: { a: 1, b: [2, 1] } },
      { ...base, project: "p" },
      { ...base, library: "l" },
      { ...base, branch: "b" },
    ]) {
      expect(idemScope(other)).not.toBe(h);
    }
  });
});
