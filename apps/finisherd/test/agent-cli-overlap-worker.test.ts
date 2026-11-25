// The CLI home's overlap check at a session's start and on the `agent.providers` line runs in the
// path worker, bounded (#530, folded in from #288's review: `sandbox.ts` checked the inventories
// and listed the session folders on the event loop). Its answers are the ones the check gave on
// the loop; a home on a mount that does not answer is refused `inventoryUnchecked` at the bound,
// the loop free (`support/path-worker-dead.ts`).
import { execFileSync } from "node:child_process";
import { chmodSync, closeSync, constants, mkdirSync, mkdtempSync, openSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { type CliHomeRule, cliHomeRule } from "../src/agent/cli-home-rule.ts";
import { overlapRefusal, refuseWritableInventory } from "../src/agent/cli-overlap.ts";
import { PathWorker } from "../src/agent/path-worker.ts";
import { linkOrSkip } from "./support/link-or-skip.ts";

const HOST = process.platform;
const DEAD_ENTRY = new URL("./support/path-worker-dead.ts", import.meta.url);
const RUN_MS = 400;

let tmp: string;
let home: string;
let proj: string;
let ws: string;
let fifo: string;
let workers: PathWorker[];
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-overlap-worker-")));
  home = join(tmp, "home");
  proj = join(tmp, "P");
  ws = join(proj, "workspace", "S1");
  mkdirSync(join(home, ".claude", "skills"), { recursive: true });
  mkdirSync(ws, { recursive: true });
  writeFileSync(join(proj, "finisher.project.json"), "{}");
  fifo = join(tmp, "mount.fifo");
  if (HOST !== "win32") execFileSync("mkfifo", [fifo]);
  workers = [];
});
afterEach(async () => {
  const end = Date.now() + 10_000;
  while (workers.some((w) => w.stuck > 0) && Date.now() < end) {
    try {
      closeSync(openSync(fifo, constants.O_WRONLY | constants.O_NONBLOCK));
    } catch {
      // No reader waits.
    }
    await new Promise((r) => setTimeout(r, 20));
  }
  expect(workers.map((w) => w.stuck)).toEqual(workers.map(() => 0));
  for (const w of workers) w.close();
  chmodSync(join(proj, "workspace"), 0o755);
  rmSync(tmp, { recursive: true, force: true });
});

function worker(dead?: readonly string[]): PathWorker {
  const w = dead === undefined ? new PathWorker({ startMs: 20_000 }) : new PathWorker({ entry: DEAD_ENTRY, workerData: { dead, fifo }, startMs: 20_000, mounts: () => dead });
  workers.push(w);
  return w;
}
async function rule(): Promise<CliHomeRule> {
  return cliHomeRule((await resolveCliHome("claudeCode", HOST, { HOME: home, USERPROFILE: home }))!, ws, HOST);
}
/** With the session roots the server gives (`listed`: none, so each `workspace/` is listed). */
const refusal = async (r: CliHomeRule, w: PathWorker, listed = false) => overlapRefusal(r, [ws], [proj], listed ? undefined : [ws], "claudeCode", HOST, w, RUN_MS);

describe.skipIf(HOST === "win32")("the overlap check in the path worker (#530)", () => {
  test("a home with no source in a writable area passes; one reaching the workspace is refused naming its folder, as on the loop", async () => {
    const r = await rule();
    expect(await refusal(r, worker())).toBeUndefined();
    mkdirSync(join(ws, "store"));
    linkOrSkip(join(ws, "store"), join(home, ".claude", "unknown-folder"), true);
    const e = await refusal(r, worker());
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "inventoryWritable" } });
    expect((e?.details as { folder?: string }).folder).toContain("unknown-folder");
    // The same answer the check on the loop gives.
    expect(() => refuseWritableInventory(r, [ws], "claudeCode")).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "inventoryWritable" }) }));
  });

  test("without session roots, a workspace that cannot be listed is refused workspaceUnlisted, listed in the worker", async () => {
    const r = await rule();
    chmodSync(join(proj, "workspace"), 0o000);
    expect(await refusal(r, worker(), true)).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "workspaceUnlisted" } });
  });

  test("a home on a mount that does not answer is refused inventoryUnchecked at the bound; the loop keeps turning", async () => {
    const r = await rule();
    let ticks = 0;
    const tick = setInterval(() => ticks++, 10);
    const t0 = performance.now();
    try {
      expect(await refusal(r, worker([join(home, ".claude")]))).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "inventoryUnchecked" } });
    } finally {
      clearInterval(tick);
    }
    expect(performance.now() - t0).toBeGreaterThanOrEqual(RUN_MS - 20);
    expect(ticks).toBeGreaterThan(RUN_MS / 10 / 4);
  });
  test("another project on a stuck mount is left out of a start's check, named, never refusing every start (#530 review)", async () => {
    const r = await rule();
    const other = join(tmp, "P2");
    mkdirSync(join(other, "workspace"), { recursive: true });
    const w = worker([other]);
    // The first check meets the dead project's listing: late, and its thread is stuck there.
    expect(await overlapRefusal(r, [ws], [proj, other], undefined, "claudeCode", HOST, w, RUN_MS)).toMatchObject({ details: { reason: "inventoryUnchecked" } });
    expect(w.places).toEqual([other]);
    // The next start leaves it out, says so, and is checked on the rest.
    const left: string[] = [];
    expect(await overlapRefusal(r, [ws], [proj, other], undefined, "claudeCode", HOST, w, RUN_MS, (f) => left.push(...f))).toBeUndefined();
    expect(left).toEqual([other]);
    // The session's own roots are never left out: a home reaching its workspace is still refused.
    mkdirSync(join(ws, "store"));
    linkOrSkip(join(ws, "store"), join(home, ".claude", "unknown-folder"), true);
    expect(await overlapRefusal(r, [ws], [proj, other], undefined, "claudeCode", HOST, w, RUN_MS)).toMatchObject({ details: { reason: "inventoryWritable" } });
    expect(w.stuck).toBe(1);
  });
});
