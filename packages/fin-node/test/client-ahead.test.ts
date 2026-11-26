// A client one additive model step ahead of this server (#720, owner ruling 2026-11-25, option 1):
// it sends at its own version with its floor (`minSchemaVersion`). This server meets the floor,
// reads the edit with the strict read it applies to all new input, and stores it at its own
// version; an op or key it cannot read refuses that one edit `EDIT_TOO_NEW {serverSchema,
// clientSchema, op?, key?}`. Without a floor, or with one above this server, the edit keeps the
// `SCHEMA_VERSION` refusal a client reads as final.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { Engine, type FinNodeError } from "../index.js";

const NEXT = SCHEMA_VERSION + 1;

let tmp: string;
let engine: Engine | undefined;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "fin-node-ahead-"));
});

afterEach(async () => {
  await engine?.close();
  engine = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

const marker = (label: string): object => ({ op: "marker.add", id: "$m", timeline: "tl1", at: "1", label });

function tx(txId: string, baseRev: number, ops: unknown[], o: { version?: number; floor?: number | undefined; seenRev?: number } = {}): string {
  const t: Record<string, unknown> = { txId, author: "test", branch: "main", baseRev, schemaVersion: o.version ?? NEXT, ops };
  if (o.floor !== undefined) t.minSchemaVersion = o.floor;
  if (o.seenRev !== undefined) t.seenRev = o.seenRev;
  return JSON.stringify(t);
}

async function rejection(p: Promise<unknown>): Promise<FinNodeError> {
  try {
    await p;
  } catch (e) {
    return e as FinNodeError;
  }
  throw new Error("expected a rejection");
}

async function open(): Promise<Engine> {
  engine = await Engine.create(join(tmp, "server-data"), join(tmp, "Project"), "Demo", "30");
  return engine;
}

describe("a client one model step ahead", () => {
  test("plain_edit_at_n_plus_1_with_floor_n_is_stored_at_n", async () => {
    const e = await open();
    const { generation } = JSON.parse(await e.snapshot("main")) as { generation: unknown };
    const meta = JSON.stringify({ seenGeneration: generation });
    const c = JSON.parse(await e.commit(tx("t1", 0, [marker("ahead")], { floor: SCHEMA_VERSION, seenRev: 0 }), undefined, meta));
    expect(c.rev).toBe(1);
    expect(c.tx.schemaVersion).toBe(SCHEMA_VERSION);
    expect(c.tx.minSchemaVersion).toBeUndefined();
    // The seen-rev it was stamped with is stored as sent (arch D41).
    expect(c.tx.seenRev).toBe(0);
    const [stored] = JSON.parse(await e.opsSince("main", 0));
    expect(stored.tx.schemaVersion).toBe(SCHEMA_VERSION);
    expect(stored.tx.seenRev).toBe(0);
    // A resend of the same edit (a pending queue's frozen form) is answered with its commit.
    const again = JSON.parse(await e.commit(tx("t1", 0, [marker("ahead")], { floor: SCHEMA_VERSION, seenRev: 0 }), undefined, meta));
    expect(again.rev).toBe(1);
    expect(await e.head("main")).toBe(1);
  });

  test("an_unknown_op_is_edit_too_new_for_that_edit_only", async () => {
    const e = await open();
    const refused = await rejection(e.commit(tx("t1", 0, [marker("a"), { op: "skew.probe", value: "seen" }], { floor: SCHEMA_VERSION })));
    expect(refused.code).toBe("EDIT_TOO_NEW");
    expect(refused.details).toEqual({ serverSchema: SCHEMA_VERSION, clientSchema: NEXT, op: "skew.probe" });
    expect(refused.message).toContain("server update needed");
    expect(refused.fix).toBe(`update the server to model schema ${NEXT}`);
    expect(await e.head("main")).toBe(0);
    // Per edit: the next edit that uses nothing new is committed.
    const c = JSON.parse(await e.commit(tx("t2", 0, [marker("b")], { floor: SCHEMA_VERSION })));
    expect([c.rev, c.tx.schemaVersion]).toEqual([1, SCHEMA_VERSION]);
  });

  test("an_unread_key_is_edit_too_new_naming_the_op_and_key", async () => {
    const e = await open();
    const refused = await rejection(e.commit(tx("t1", 0, [{ ...marker("a"), glow: true }], { floor: SCHEMA_VERSION })));
    expect(refused.code).toBe("EDIT_TOO_NEW");
    expect(refused.details).toEqual({ serverSchema: SCHEMA_VERSION, clientSchema: NEXT, op: "marker.add", key: "glow" });
  });

  test("no_floor_or_a_floor_above_is_schema_version", async () => {
    const e = await open();
    for (const floor of [undefined, NEXT]) {
      const refused = await rejection(e.commit(tx("t1", 0, [marker("a")], { floor })));
      expect(refused.code, String(floor)).toBe("SCHEMA_VERSION");
      expect(refused.details, String(floor)).toMatchObject({ expected: SCHEMA_VERSION, actual: NEXT });
    }
    expect(await e.head("main")).toBe(0);
  });

  // Review finding 3: what no op and no key explains is a malformed tx, not a newer one.
  test("a_malformed_tx_ahead_keeps_invalid_op", async () => {
    const e = await open();
    const missing = JSON.parse(tx("t1", 0, [marker("a")], { floor: SCHEMA_VERSION })) as Record<string, unknown>;
    delete missing.txId;
    const wrong = { ...(JSON.parse(tx("t1", 0, [marker("a")], { floor: SCHEMA_VERSION })) as object), baseRev: "zero" };
    for (const bad of [missing, wrong]) {
      const refused = await rejection(e.commit(JSON.stringify(bad)));
      expect(refused.code, JSON.stringify(bad)).toBe("INVALID_OP");
    }
    expect(await e.head("main")).toBe(0);
  });

  // Review finding 4: an edit that decodes but names a parameter this model has no spec for fails
  // at apply; from a client ahead that is EDIT_TOO_NEW naming the path, for that edit only.
  test("an_unknown_param_at_apply_is_edit_too_new_naming_the_path", async () => {
    const e = await open();
    const set = { op: "timeline.set", timeline: "tl1", path: "futureParam", value: 1 };
    const refused = await rejection(e.commit(tx("t1", 0, [set], { floor: SCHEMA_VERSION })));
    expect(refused.code, refused.message).toBe("EDIT_TOO_NEW");
    expect(refused.details).toEqual({ serverSchema: SCHEMA_VERSION, clientSchema: NEXT, key: "futureParam" });
    expect(refused.message).toContain("futureParam");
    // At this server's own version it stays the plain refusal.
    expect((await rejection(e.commit(tx("t2", 0, [set], { version: SCHEMA_VERSION })))).code).toBe("PARAM_UNKNOWN");
    expect(await e.head("main")).toBe(0);
  });

  // Review finding (last): only a refusal that depends on this model's specs alone is EDIT_TOO_NEW;
  // a bound beyond the spec is (a newer model may widen it), a structural bound every model holds
  // keeps its code. At this server's own version both keep theirs.
  test("a_spec_bound_ahead_is_edit_too_new_a_structural_one_keeps_its_code", async () => {
    const e = await open();
    const gain = { op: "track.set", track: "t1", path: "gain", value: 1000 };
    const refused = await rejection(e.commit(tx("t1", 0, [gain], { floor: SCHEMA_VERSION })));
    expect(refused.code, refused.message).toBe("EDIT_TOO_NEW");
    expect(refused.details).toEqual({ serverSchema: SCHEMA_VERSION, clientSchema: NEXT, key: "gain" });
    expect((await rejection(e.commit(tx("t2", 0, [gain], { version: SCHEMA_VERSION })))).code).toBe("INVALID_RANGE");
    const size = { op: "timeline.set", timeline: "tl1", path: "resolution", value: [0, 0] };
    for (const o of [{ floor: SCHEMA_VERSION }, { version: SCHEMA_VERSION }]) {
      const kept = await rejection(e.commit(tx("t3", 0, [size], o)));
      expect(kept.code, JSON.stringify(o)).toBe("INVALID_RANGE");
    }
    expect(await e.head("main")).toBe(0);
  });

  // Review finding 5: `fontsPlan`, the pre-check `fin` runs before its commit, reads a client
  // ahead's ops as the commit does, so it answers EDIT_TOO_NEW, not "ops do not decode".
  test("fonts_plan_reads_ops_ahead_as_the_commit_does", async () => {
    const e = await open();
    const plan = (ops: unknown[], version?: number, floor?: number) => e.fontsPlan("main", JSON.stringify(ops), version ?? null, floor ?? null);
    expect(JSON.parse(await plan([marker("a")], NEXT, SCHEMA_VERSION))).toEqual({ ops: [], notes: [] });
    const unknown = await rejection(plan([marker("a"), { op: "skew.probe", value: "seen" }], NEXT, SCHEMA_VERSION));
    expect(unknown.code, unknown.message).toBe("EDIT_TOO_NEW");
    expect(unknown.details).toEqual({ serverSchema: SCHEMA_VERSION, clientSchema: NEXT, op: "skew.probe" });
    const key = await rejection(plan([{ ...marker("a"), glow: true }], NEXT, SCHEMA_VERSION));
    expect(key.details).toEqual({ serverSchema: SCHEMA_VERSION, clientSchema: NEXT, op: "marker.add", key: "glow" });
    const param = await rejection(plan([{ op: "timeline.set", timeline: "tl1", path: "futureParam", value: 1 }], NEXT, SCHEMA_VERSION));
    expect(param.details).toEqual({ serverSchema: SCHEMA_VERSION, clientSchema: NEXT, key: "futureParam" });
    // Without the stamp (a client at this version, or one before #720) nothing changes.
    expect((await rejection(plan([{ op: "skew.probe", value: "seen" }]))).code).toBe("INVALID_OP");
    expect((await rejection(plan([{ op: "skew.probe", value: "seen" }], NEXT))).code).toBe("INVALID_OP");
  });

  test("a_current_tx_with_its_floor_is_committed", async () => {
    const e = await open();
    const c = JSON.parse(await e.commit(tx("t1", 0, [marker("a")], { version: SCHEMA_VERSION, floor: SCHEMA_VERSION - 1 })));
    expect([c.rev, c.tx.schemaVersion]).toEqual([1, SCHEMA_VERSION]);
  });
});
