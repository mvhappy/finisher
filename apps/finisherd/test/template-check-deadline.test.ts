// One deadline for a template's check (D4; landing review of b8cbee63, S1): `asset.probe` and the
// commit gate wait for `media.templateCheck` within the budget table's `serverWaitMs.svgCheck`
// (the wait `fin` holds `asset.probe` and a `tx.commit` adding a template for), as a whole: a
// second run after a lost staging gets what is left of the first's deadline, and a commit adding
// several templates checks them all under one deadline.
import { mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { JobView, Probe } from "@finisher/contracts";
import { BUDGETS } from "@finisher/contracts/budgets";
import { Effect } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import type { Deadline } from "../src/media/deadline.ts";
import { makeTemplateChecks, TEMPLATE_CHECK_WAIT_MS, type TemplateChecks } from "../src/media/template-check.ts";
import { templateGate } from "../src/media/template-gate.ts";

let work: string;
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-template-deadline-")));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

describe("template check deadline", () => {
  test("the wait is the budget table's, the one fin holds asset.probe for", () => {
    expect(TEMPLATE_CHECK_WAIT_MS).toBe(BUDGETS.serverWaitMs.svgCheck);
  });

  test("a second run of a check gets what is left of one deadline", async () => {
    const waits: number[] = [];
    let runs = 0;
    const checks = makeTemplateChecks({
      serverData: mkdtempSync(join(work, "sd-")),
      waitMs: 600,
      engine: () => ({
        submit: () => Effect.sync(() => ({ id: `j${++runs}` }) as JobView),
        wait: (_ids, opts) => {
          waits.push(opts.timeoutMs);
          const lost = { id: `j${runs}`, state: "failed", error: { code: "JOB_INPUT_INVALID", message: "staging gone", details: {} } } as unknown as JobView;
          return Effect.as(Effect.sleep(runs === 1 ? 400 : 0), [lost]);
        },
      }),
    });
    const stage = join(work, "stage.lottie");
    writeFileSync(stage, "bytes");
    await Effect.runPromiseExit(checks.check("fp1:a", stage));
    expect(runs).toBe(2);
    expect(waits[0]).toBeLessThanOrEqual(600);
    expect(waits[1]).toBeLessThanOrEqual(600 - 400 + 20);
  });

  test("a commit adding several templates checks them under one deadline", async () => {
    const left: number[] = [];
    const checks: Pick<TemplateChecks, "stagePath" | "discard" | "check"> = {
      stagePath: () => join(work, "unused.lottie"),
      discard: async () => {},
      check: (_fingerprint, _stage, _asset, deadline?: Deadline) =>
        Effect.gen(function* () {
          left.push(deadline?.leftMs() ?? Number.NaN);
          yield* Effect.sleep(300);
          return { frames: 1, millis: 1 } as never;
        }),
    };
    const probeFor = ((_p: unknown, _c: unknown, _id: string, path: string) =>
      Effect.succeed({ kind: "lottieTemplate", fingerprint: path.endsWith("a.lottie") ? "fa" : "fb" } as unknown as Probe)) as never;
    const gate = templateGate({ checks, probeFor, waitMs: 1_000 });
    const tx = {
      ops: [
        { op: "asset.add", id: "$a", kind: "lottieTemplate", location: { root: { kind: "project" }, path: "a.lottie" }, fingerprint: "fa" },
        { op: "asset.add", id: "$b", kind: "lottieTemplate", location: { root: { kind: "project" }, path: "b.lottie" }, fingerprint: "fb" },
      ],
    };
    await Effect.runPromise(gate("p1", { project: "/t", libraries: {}, folders: {} }, tx, undefined));
    expect(left).toHaveLength(2);
    expect(left[0]).toBeLessThanOrEqual(1_000);
    expect(left[1]).toBeLessThanOrEqual(1_000 - 300 + 20);
  });

  test("a template met after the commit's deadline is spent is TEMPLATE_UNCHECKED {timeout}, never probed", async () => {
    let checked = 0;
    let probed = 0;
    const checks: Pick<TemplateChecks, "stagePath" | "discard" | "check"> = {
      stagePath: () => join(work, "unused.lottie"),
      discard: async () => {},
      check: () =>
        Effect.gen(function* () {
          checked += 1;
          yield* Effect.sleep(300);
          return { frames: 1, millis: 1 } as never;
        }),
    };
    const probeFor = ((_p: unknown, _c: unknown, _id: string, path: string) => {
      probed += 1;
      return Effect.succeed({ kind: "lottieTemplate", fingerprint: path.endsWith("a.lottie") ? "fa" : "fb" } as unknown as Probe);
    }) as never;
    const gate = templateGate({ checks, probeFor, waitMs: 200 });
    const tx = {
      ops: [
        { op: "asset.add", id: "$a", kind: "lottieTemplate", location: { root: { kind: "project" }, path: "a.lottie" }, fingerprint: "fa" },
        { op: "asset.add", id: "$b", kind: "lottieTemplate", location: { root: { kind: "project" }, path: "b.lottie" }, fingerprint: "fb" },
      ],
    };
    const e = await Effect.runPromise(Effect.flip(gate("p1", { project: "/t", libraries: {}, folders: {} }, tx, undefined)));
    expect([e.code, (e.details as { reason?: string; asset?: string }).reason, (e.details as { asset?: string }).asset]).toEqual(["TEMPLATE_UNCHECKED", "timeout", "$b"]);
    expect([probed, checked]).toEqual([1, 1]);
  });
});
