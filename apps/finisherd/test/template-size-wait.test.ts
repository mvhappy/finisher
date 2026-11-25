// #238: a look's wait for a template's size class (`media/template-size-wait.ts`): the `media`
// family's host call `media.templateSizeCheck` answers at once when the kept verdicts decide the
// class, else starts the class's check from the job's own manifest and binding and waits for it
// within half the job's limit, answering the verdicts it then holds for the worker's bytes.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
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
  const listed = [{ fingerprint: "fp0", blake3: "a".repeat(64) }, { fingerprint: "fp1", blake3: B3 }];
  writeFileSync(join(root, "j1", "in", "template-checks.json"), JSON.stringify({ version: 1, checks: listed }));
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

/** A call of job `j1` of `root` (its directory for the attempt). */
const ctxOf = (root: string, kind = "media.look", startedAt = Date.now()): CallCtx => ({ job: { id: "j1", kind, startedAt } as never, role: "worker", owner: { kind: "system", id: "t" }, jobDir: join(root, "j1") });
const ask = (params: object) => ({ fingerprint: "fp1", blake3: B3, side: 1024, ...params });
const run = (call: ReturnType<typeof templateSizeOnCall>, c: CallCtx, params: unknown, method = TEMPLATE_SIZE_CALL) => Effect.runPromise(call(c, method, params) as Effect.Effect<unknown>);

describe("the media family's media.templateSizeCheck call", () => {
  test("a class the kept verdicts decide answers at once, starting nothing", async () => {
    const c = checks({ fingerprint: "fp1", blake3: B3, side: 2048, refused: { side: 8192, reason: "memory" } });
    const root = jobsRoot();
    const call = templateSizeOnCall({ checks: c.checks, kinds: { "media.look": 60 } });
    for (const side of [1024, 8192]) expect(await run(call, ctxOf(root), ask({ side }))).toEqual({ checked: c.state.pass });
    expect(c.state.ensured).toEqual([]);
  });

  test("an undecided class is checked from the job's own original and waited for", async () => {
    const c = checks({ fingerprint: "fp1", blake3: B3 }, async (side) => {
      c.state.pass = { fingerprint: "fp1", blake3: B3, side };
    });
    const root = jobsRoot();
    const call = templateSizeOnCall({ checks: c.checks, kinds: { "media.look": 60 } });
    expect(await run(call, ctxOf(root), ask({ side: 2048 }))).toEqual({ checked: { fingerprint: "fp1", blake3: B3, side: 2048 } });
    expect(c.state.ensured).toEqual([["fp1", "/lib/title.lottie", 2048]]);
    // The job's list now says what the look drew with (a replay asks no host).
    const listed = JSON.parse(readFileSync(join(root, "j1", "in", "template-checks.json"), "utf8"));
    expect(listed).toEqual({ version: 1, checks: [{ fingerprint: "fp0", blake3: "a".repeat(64) }, { fingerprint: "fp1", blake3: B3, side: 2048 }] });
  });

  test("a check past half the job's limit is not waited for: the verdicts held then are answered", async () => {
    const c = checks({ fingerprint: "fp1", blake3: B3 }, () => new Promise(() => {}));
    const root = jobsRoot();
    const call = templateSizeOnCall({ checks: c.checks, kinds: { "media.previewFrames": 0.4 } });
    const t0 = Date.now();
    expect(await run(call, ctxOf(root, "media.previewFrames"), ask({}))).toEqual({ checked: { fingerprint: "fp1", blake3: B3 } });
    expect(Date.now() - t0).toBeLessThan(5_000);
    expect(c.state.ensured).toHaveLength(1);
  });

  test("other bytes, or a template the job does not name, answer nothing", async () => {
    const other = checks({ fingerprint: "fp1", blake3: "c".repeat(64) });
    const call = templateSizeOnCall({ checks: other.checks, kinds: { "media.look": 60 } });
    expect(await run(call, ctxOf(jobsRoot()), ask({}))).toEqual({});
    // No job directory (a helper's call): nothing to read.
    expect(await run(call, { ...ctxOf(jobsRoot()), jobDir: undefined } as never, ask({}))).toEqual({});
    const unnamed = checks({ fingerprint: "fp1", blake3: B3 });
    const root = mkdtempSync(join(work, "jobs-"));
    mkdirSync(join(root, "j1", "in"), { recursive: true });
    writeBoundManifest(join(root, "j1", "in"), { assets: [{ asset: "g2", kind: "image", fingerprint: "fp1", original: ORIGINAL }] });
    const call2 = templateSizeOnCall({ checks: unnamed.checks, kinds: { "media.look": 60 } });
    expect(await run(call2, ctxOf(root), ask({}))).toEqual({});
    expect(unnamed.state.ensured).toEqual([]);
  });

  test("a malformed call, another method or another kind's is refused", async () => {
    const root = jobsRoot();
    const call = templateSizeOnCall({ checks: checks(undefined).checks, kinds: { "media.look": 60 } });
    for (const params of [ask({ side: 3000 }), ask({ blake3: "x" }), ask({ fingerprint: "" }), null]) {
      await expect(run(call, ctxOf(root), params)).rejects.toMatchObject({ code: "INVALID_REQUEST" });
    }
    await expect(run(call, ctxOf(root), ask({}), "media.other")).rejects.toMatchObject({ code: "INVALID_REQUEST" });
    await expect(run(call, ctxOf(root, "media.render"), ask({}))).rejects.toMatchObject({ code: "INVALID_REQUEST" });
  });

  test("the wait is half the job's limit less what it used", () => {
    expect(templateSizeWaitMs(60, 1_000, 1_000)).toBe(30_000);
    expect(templateSizeWaitMs(60, 1_000, 21_000)).toBe(10_000);
    expect(templateSizeWaitMs(60, 1_000, 50_000)).toBe(0);
    expect(templateSizeWaitMs(10, undefined, 5)).toBe(5_000);
  });
});
