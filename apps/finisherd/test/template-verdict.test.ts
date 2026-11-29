// `media.templateVerdict` (6F Task 17): the look's listing of a Lottie template asset for a client
// that draws Lottie itself. A pass is the kept pass of the fingerprint's bytes (BLAKE3 and size
// classes, as `in/template-checks.json` lists it); a kept refusal is `fail`; else the look's own
// background check starts and the answer is `checking`. finisherd never reads the bytes here.
import type { TemplateChecked } from "@finisher/core-types";
import { MediaTemplateVerdictPayload } from "@finisher/contracts";
import { join } from "node:path";
import { Effect, Schema } from "effect";
import { describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { makeTemplateVerdicts, type TemplateVerdictDeps } from "../src/media/template-verdict.ts";

const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
/** The template's file as finisherd joins it (`\proj\t.lottie` on Windows). */
const FILE = join("/proj", "t.lottie");
const lt = { kind: "lottieTemplate", fingerprint: "fp1:a", location: { root: { kind: "project" }, path: "t.lottie" } };

function fixture(o: { pass?: TemplateChecked; refused?: boolean; checks?: false; assets?: Record<string, unknown> } = {}) {
  const ensured: Array<[string, string, number | undefined]> = [];
  const deps: TemplateVerdictDeps = {
    registry: {
      ensure: () => Effect.void,
      resolveBranch: (_p: string, b: string) => (b === "main" ? Effect.succeed("main") : Effect.fail(finError("BRANCH_NOT_FOUND", `no branch ${b}`, { branch: b }))),
      snapshot: () => Effect.succeed({ rev: 1, project: { assets: o.assets ?? { lt1: lt, im1: { kind: "image", fingerprint: "fp2:b" } } }, generation: { incarnation: "i", n: 0 } }),
      dirOf: () => "/proj",
    } as never,
    ...(o.checks === false
      ? {}
      : {
          checks: {
            passing: async (fp) => (fp === "fp1:a" ? o.pass : undefined),
            refused: async () => o.refused === true,
            ensure: async (fp, path, side) => {
              ensured.push([fp, path, side]);
            },
          },
        }),
  };
  return { verdicts: makeTemplateVerdicts(deps), ensured };
}

/** The error `e` fails with. */
const errOf = (e: Effect.Effect<unknown, unknown>) => Effect.runPromise(Effect.flip(e)) as Promise<{ code: string; details: Record<string, unknown> }>;

describe("media.templateVerdict", () => {
  test("template_verdict_is_the_looks_listing", async () => {
    const pass: TemplateChecked = { fingerprint: "fp1:a", blake3: "b".repeat(64), side: 1024, refused: { side: 4096, reason: "memory" } };
    const f = fixture({ pass });
    expect(await Effect.runPromise(f.verdicts.answer({ projectId: P, asset: "lt1" }))).toEqual({ state: "pass", blake3: pass.blake3, side: 1024, sizeRefusal: { side: 4096, reason: "memory" } });
    // A class the pass covers, or one a refusal decides, starts nothing.
    await Effect.runPromise(f.verdicts.answer({ projectId: P, asset: "lt1", side: 1024 }));
    await Effect.runPromise(f.verdicts.answer({ projectId: P, asset: "lt1", side: 8192 }));
    expect(f.ensured).toEqual([]);
    // A class neither covers: the look's sized check of it starts, the pass is still the answer.
    expect((await Effect.runPromise(f.verdicts.answer({ projectId: P, asset: "lt1", side: 2048 }))).state).toBe("pass");
    expect(f.ensured).toEqual([["fp1:a", FILE, 2048]]);
  });

  test("template_verdict_miss_starts_the_looks_check", async () => {
    const f = fixture();
    expect(await Effect.runPromise(f.verdicts.answer({ projectId: P, asset: "lt1" }))).toEqual({ state: "checking" });
    expect(f.ensured).toEqual([["fp1:a", FILE, undefined]]);
    const r = fixture({ refused: true });
    expect(await Effect.runPromise(r.verdicts.answer({ projectId: P, asset: "lt1" }))).toEqual({ state: "fail", code: "TEMPLATE_INVALID" });
    expect(r.ensured).toEqual([]);
  });

  test("template_verdict_refusals", async () => {
    const f = fixture();
    expect(await errOf(f.verdicts.answer({ projectId: P, asset: "nope" }))).toMatchObject({ code: "ASSET_NOT_FOUND" });
    expect(await errOf(f.verdicts.answer({ projectId: P, asset: "im1" }))).toMatchObject({ code: "ASSET_TYPE_UNSUPPORTED", details: { kind: "image" } });
    expect(await errOf(f.verdicts.answer({ projectId: P, asset: "lt1", branch: "x" }))).toMatchObject({ code: "BRANCH_NOT_FOUND" });
    const none = fixture({ checks: false });
    expect(await errOf(none.verdicts.answer({ projectId: P, asset: "lt1" }))).toMatchObject({ code: "TEMPLATE_UNCHECKED", details: { reason: "workerUnavailable", asset: "lt1", fingerprint: "fp1:a" } });
  });
});

test("template_verdict_side_is_a_size_class", () => {
  // `side` asks for a sized check, so it is one of the classes a check draws (fin-media's
  // `TEMPLATE_SIZE_CLASSES`); the base check's 256 needs no asking.
  const decode = Schema.decodeUnknownSync(MediaTemplateVerdictPayload);
  for (const side of [1024, 2048, 4096, 8192]) expect(decode({ projectId: P, asset: "lt1", side }).side).toBe(side);
  for (const side of [256, 1, 300, 16384, 1024.5]) expect(() => decode({ projectId: P, asset: "lt1", side }), String(side)).toThrow();
});
