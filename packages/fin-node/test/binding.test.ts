// Session bindings in the engine (U2 stage 3 Task 11; spec 4 §4.9.3 "Bound sessions"):
// `engine.bind(branch)` resolves to a `Binding` that keeps the branch's lease from its idle
// release until `release()` or its garbage collection. It acquires nothing.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setFlagsFromString } from "node:v8";
import { runInNewContext } from "node:vm";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { Engine } from "../index.js";

setFlagsFromString("--expose-gc");
const gc = runInNewContext("gc") as () => void;

let tmp: string;
let engines: Engine[] = [];

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "fin-node-binding-"));
});

afterEach(async () => {
  for (const e of engines) await e.close().catch(() => undefined);
  engines = [];
  rmSync(tmp, { recursive: true, force: true });
});

const tx = (txId: string, branch: string, baseRev: number): string =>
  JSON.stringify({
    txId,
    author: "test",
    branch,
    baseRev,
    schemaVersion: SCHEMA_VERSION,
    ops: [{ op: "asset.add", id: "$a", location: { root: { kind: "project" }, path: `media/${txId}.mov` }, duration: "600", video: { width: 1920, height: 1080, rate: "30" }, audio: null, fingerprint: `fp2:${"f".repeat(64)}` }],
  });

async function project(): Promise<{ e: Engine; side: string }> {
  const e = await Engine.create(join(tmp, "server-data"), join(tmp, "Project"), "Demo", "30");
  engines.push(e);
  await e.commit(tx("t0", "main", 0));
  const made = JSON.parse(await e.branchCreate(JSON.stringify({ txId: "b1", author: "test", name: "side", from: "main" })));
  return { e, side: made.branchInfo.id as string };
}

describe("engine.bind", () => {
  test("each binding counts on its branch until released; release twice is a no-op", async () => {
    const { e, side } = await project();
    const a = await e.bind("side");
    const b = await e.bind(side);
    expect(await e.bindingsForTest(side)).toBe(2);
    expect(await e.bindingsForTest("main")).toBe(0);
    a.release();
    a.release();
    expect(await e.bindingsForTest(side)).toBe(1);
    b.release();
    expect(await e.bindingsForTest(side)).toBe(0);
  });

  test("a binding ends when garbage collected", async () => {
    const { e } = await project();
    await (async () => {
      await e.bind("main");
    })();
    expect(await e.bindingsForTest("main")).toBe(1);
    const end = Date.now() + 5_000;
    while ((await e.bindingsForTest("main")) !== 0 && Date.now() < end) {
      gc();
      await new Promise((r) => setTimeout(r, 10));
    }
    expect(await e.bindingsForTest("main")).toBe(0);
  });

  test("a binding acquires no lease", async () => {
    const { e } = await project();
    e.releaseLeaseForTest("main");
    // `main`'s lease as status lists it (`leases.main`, U2 stage 3 Task 12): let go, not held.
    const mainLease = async () => JSON.parse(await e.status()).leases.main.state as string;
    const before = await mainLease();
    expect(before).toBe("lost");
    const bound = await e.bind("main");
    expect(await mainLease()).toBe(before);
    // The next write takes it, as any write does.
    await e.commit(tx("t1", "main", await e.head("main")));
    expect(await mainLease()).toBe("held");
    bound.release();
  });

  test("an unknown branch is BRANCH_NOT_FOUND; a closed engine ENGINE_CLOSED; a release after close is harmless", async () => {
    const { e } = await project();
    await expect(e.bind("nope")).rejects.toMatchObject({ code: "BRANCH_NOT_FOUND" });
    const bound = await e.bind("main");
    await e.close();
    await expect(e.bind("main")).rejects.toMatchObject({ code: "ENGINE_CLOSED" });
    expect(() => bound.release()).not.toThrow();
  });
});
