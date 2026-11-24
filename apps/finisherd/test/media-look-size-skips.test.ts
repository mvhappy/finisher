// #238 at the looks' kinds: a look's `in/template-checks.json` carries each pass's size classes
// (`side`, `refused`), and `media.look`'s and `media.previewFrames`' `onSucceeded` start the sized
// check their skips ask for (`noteTemplateSizeSkips`), from the host's own manifest.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { TemplateChecked } from "@finisher/core-types";
import { Effect } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { mediaLookKind } from "../src/jobs/kinds/media.look.ts";
import { mediaPreviewFramesKind } from "../src/jobs/kinds/media.previewFrames.ts";
import { writeLookTemplateChecks } from "../src/media/template-check.ts";

let work: string;
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-look-size-")));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const ORIGINAL = { path: "/lib/title.lottie", size: 1, mtimeNs: "1" };
const manifest = { version: 1, assets: [{ asset: "g1", kind: "lottieTemplate", fingerprint: "fp1", original: ORIGINAL, proxies: [] }], fonts: {}, pcm: {} };
const SKIP = { code: "TEMPLATE_UNCHECKED", details: { reason: "sizeUnchecked", side: 2048, asset: "g1", fingerprint: "fp1", retryable: true } };

/** Fake checks: `fp1` passes up to 2048 and is refused at 8192; `ensure` calls are kept. */
function checks() {
  const ensured: unknown[] = [];
  const pass: TemplateChecked = { fingerprint: "fp1", blake3: "b3", side: 2048, refused: { side: 8192, reason: "memory" } };
  return {
    ensured,
    checks: {
      staged: () => undefined,
      passing: async (fp: string) => (fp === "fp1" ? pass : undefined),
      ensure: async (...a: unknown[]) => void ensured.push(a),
    },
  };
}

/** A job directory `j1` under a fresh jobs root, its `in/manifest.json` written. */
function jobsRoot(): string {
  const root = realpathSync(mkdtempSync(join(work, "jobs-")));
  mkdirSync(join(root, "j1", "in"), { recursive: true });
  mkdirSync(join(root, "j1", "out"), { recursive: true });
  writeFileSync(join(root, "j1", "in", "manifest.json"), JSON.stringify(manifest));
  return root;
}

describe("in/template-checks.json", () => {
  test("carries each pass's side and refusal", async () => {
    const inDir = join(jobsRoot(), "j1", "in");
    await writeLookTemplateChecks(inDir, checks().checks);
    const file = JSON.parse(readFileSync(join(inDir, "template-checks.json"), "utf8"));
    expect(file).toEqual({ version: 1, checks: [{ fingerprint: "fp1", blake3: "b3", side: 2048, refused: { side: 8192, reason: "memory" } }] });
  });
});

describe("onSucceeded starts the sized check a skip asks for", () => {
  test("media.look", async () => {
    const root = jobsRoot();
    const dir = realpathSync(mkdtempSync(join(work, "proj-")));
    const c = checks();
    const k = mediaLookKind({ serverData: join(work, "sd-none"), jobsRoot: root, templateChecks: c.checks, projects: { prepareMediaJob: () => Effect.die("unused"), dirOf: () => dir } });
    const params = { timeline: "tl1", at: [], outName: "look", projectId: "p", branch: "main", rev: 1, planSamples: [] };
    const ctx = { job: { id: "j1", params }, result: { frames: [], skipped: [SKIP, { code: "TEMPLATE_UNCHECKED", details: { reason: "noVerdict", fingerprint: "fp1" } }], adapter: {}, stats: {} }, extra: { planSamples: [], rev: 1 }, items: new Map(), rerun: false };
    await Effect.runPromise(k.onSucceeded?.(ctx as never) as Effect.Effect<unknown>);
    expect(c.ensured).toEqual([["fp1", "/lib/title.lottie", 2048]]);
  });

  test("media.previewFrames", async () => {
    const root = jobsRoot();
    const c = checks();
    const k = mediaPreviewFramesKind({ serverData: join(work, "sd-none"), jobsRoot: root, templateChecks: c.checks, projects: { prepareMediaJob: () => Effect.die("unused") }, cache: () => ({ commit: async () => {} }) as never });
    const ctx = { job: { id: "j1", params: { keys: [], projectId: "p" } }, result: { frames: [], skipped: [SKIP], stats: {} }, extra: {}, items: new Map(), rerun: false };
    await Effect.runPromise(k.onSucceeded?.(ctx as never) as Effect.Effect<unknown>);
    expect(c.ensured).toEqual([["fp1", "/lib/title.lottie", 2048]]);
  });
});
