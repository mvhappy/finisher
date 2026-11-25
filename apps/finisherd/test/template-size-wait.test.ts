// #238: a look's wait for a template's size class (`media/template-size-wait.ts`): the `media`
// family's host call `media.templateSizeCheck` answers at once when the kept verdicts decide the
// class, else starts the class's check from the job's own manifest and binding and waits for it
// within half the job's limit, answering the verdicts it then holds for the worker's bytes.
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { TemplateChecked } from "@finisher/core-types";
import { Effect } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import type { CallCtx } from "../src/jobs/kinds.ts";
import { TEMPLATE_SIZE_CALL, templateSizeOnCall, templateSizeWaitMs } from "../src/media/template-size-wait.ts";
import { writeBoundManifest } from "./support/bound-manifest.ts";

let work: string;
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-size-wait-")));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const B3 = "b".repeat(64);
const ORIGINAL = { path: "/lib/title.lottie", size: 1, mtimeNs: "1" };

/** A jobs root whose job `j1` has a bound manifest naming the template `fp1`. */
function jobsRoot(): string {
  const root = mkdtempSync(join(work, "jobs-"));
  mkdirSync(join(root, "j1", "in"), { recursive: true });
  writeBoundManifest(join(root, "j1", "in"), { assets: [{ asset: "g1", kind: "lottieTemplate", fingerprint: "fp1", original: ORIGINAL }] });
  return root;
}

/** Fake checks: `passing` answers `pass` (which `ensure` may move); `ensure` calls are kept. */
function checks(pass: TemplateChecked | undefined, onEnsure?: (side: number) => Promise<void>) {
  const state = { pass, ensured: [] as unknown[] };
  return {
    state,
    checks: {
      passing: async (fp: string) => (fp === "fp1" ? state.pass : undefined),
      ensure: async (fp: string, path: string, side?: number) => {
        state.ensured.push([fp, path, side]);
        await onEnsure?.(side ?? 0);
      },
    },
  };
}

const ctx = (kind = "media.look", startedAt = Date.now()): CallCtx => ({ job: { id: "j1", kind, startedAt } as never, role: "worker", owner: { kind: "system", id: "t" } });
const ask = (params: object) => ({ fingerprint: "fp1", blake3: B3, side: 1024, ...params });
const run = (call: ReturnType<typeof templateSizeOnCall>, c: CallCtx, params: unknown, method = TEMPLATE_SIZE_CALL) => Effect.runPromise(call(c, method, params) as Effect.Effect<unknown>);

describe("the media family's media.templateSizeCheck call", () => {
  test("a class the kept verdicts decide answers at once, starting nothing", async () => {
    const c = checks({ fingerprint: "fp1", blake3: B3, side: 2048, refused: { side: 8192, reason: "memory" } });
    const call = templateSizeOnCall({ checks: c.checks, jobsRoot: jobsRoot(), kinds: { "media.look": 60 } });
    for (const side of [1024, 8192]) expect(await run(call, ctx(), ask({ side }))).toEqual({ checked: c.state.pass });
    expect(c.state.ensured).toEqual([]);
  });

  test("an undecided class is checked from the job's own original and waited for", async () => {
    const c = checks({ fingerprint: "fp1", blake3: B3 }, async (side) => {
      c.state.pass = { fingerprint: "fp1", blake3: B3, side };
    });
    const call = templateSizeOnCall({ checks: c.checks, jobsRoot: jobsRoot(), kinds: { "media.look": 60 } });
    expect(await run(call, ctx(), ask({ side: 2048 }))).toEqual({ checked: { fingerprint: "fp1", blake3: B3, side: 2048 } });
    expect(c.state.ensured).toEqual([["fp1", "/lib/title.lottie", 2048]]);
  });

  test("a check past half the job's limit is not waited for: the verdicts held then are answered", async () => {
    const c = checks({ fingerprint: "fp1", blake3: B3 }, () => new Promise(() => {}));
    const call = templateSizeOnCall({ checks: c.checks, jobsRoot: jobsRoot(), kinds: { "media.previewFrames": 0.4 } });
    const t0 = Date.now();
    expect(await run(call, ctx("media.previewFrames"), ask({}))).toEqual({ checked: { fingerprint: "fp1", blake3: B3 } });
    expect(Date.now() - t0).toBeLessThan(5_000);
    expect(c.state.ensured).toHaveLength(1);
  });

  test("other bytes, or a template the job does not name, answer nothing", async () => {
    const other = checks({ fingerprint: "fp1", blake3: "c".repeat(64) });
    const call = templateSizeOnCall({ checks: other.checks, jobsRoot: jobsRoot(), kinds: { "media.look": 60 } });
    expect(await run(call, ctx(), ask({}))).toEqual({});
    const unnamed = checks({ fingerprint: "fp1", blake3: B3 });
    const root = mkdtempSync(join(work, "jobs-"));
    mkdirSync(join(root, "j1", "in"), { recursive: true });
    writeBoundManifest(join(root, "j1", "in"), { assets: [{ asset: "g2", kind: "image", fingerprint: "fp1", original: ORIGINAL }] });
    const call2 = templateSizeOnCall({ checks: unnamed.checks, jobsRoot: root, kinds: { "media.look": 60 } });
    expect(await run(call2, ctx(), ask({}))).toEqual({});
    expect(unnamed.state.ensured).toEqual([]);
  });

  test("a malformed call, another method or another kind's is refused", async () => {
    const call = templateSizeOnCall({ checks: checks(undefined).checks, jobsRoot: jobsRoot(), kinds: { "media.look": 60 } });
    for (const params of [ask({ side: 3000 }), ask({ blake3: "x" }), ask({ fingerprint: "" }), null]) {
      await expect(run(call, ctx(), params)).rejects.toMatchObject({ code: "INVALID_REQUEST" });
    }
    await expect(run(call, ctx(), ask({}), "media.other")).rejects.toMatchObject({ code: "INVALID_REQUEST" });
    await expect(run(call, ctx("media.render"), ask({}))).rejects.toMatchObject({ code: "INVALID_REQUEST" });
  });

  test("the wait is half the job's limit less what it used", () => {
    expect(templateSizeWaitMs(60, 1_000, 1_000)).toBe(30_000);
    expect(templateSizeWaitMs(60, 1_000, 21_000)).toBe(10_000);
    expect(templateSizeWaitMs(60, 1_000, 50_000)).toBe(0);
    expect(templateSizeWaitMs(10, undefined, 5)).toBe(5_000);
  });
});
