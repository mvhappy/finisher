// 6B-1 Task 8 review round 2, finding 3: every media kind that opens a video decoder or encoder
// hands the worker what the capability report left out (`extra.avoid`), so no job opens a
// decoder the probe dropped or an encoder it excluded (fin-workers `tests/media_avoid.rs` shows
// the worker honouring it).
import { mkdirSync, mkdtempSync, realpathSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import { mediaLookKind } from "../src/jobs/kinds/media.look.ts";
import { mediaProbeDeepKind } from "../src/jobs/kinds/media.probeDeep.ts";
import { mediaProxyKind } from "../src/jobs/kinds/media.proxy.ts";
import { mediaThumbsKind } from "../src/jobs/kinds/media.thumbs.ts";
import { avoidExtra, avoidOf } from "../src/media/avoid.ts";

const report = {
  codecs: [],
  audio: [],
  encoders: [],
  excluded: [{ backend: "videotoolbox", class: "os", codec: "h264", reason: "hung", code: "ENCODER_HUNG" }],
  dropped: [{ backend: "videotoolbox", class: "os", codec: "av1", reason: "failed" }],
  gpu: null,
  worker: {},
};
const AVOID = { decoders: [{ backend: "videotoolbox", codec: "av1" }], encoders: [{ backend: "videotoolbox", codec: "h264" }] };

describe("the avoid set", () => {
  test("is the report's dropped decoders and excluded encoders", () => {
    expect(avoidOf(report)).toEqual(AVOID);
    expect(avoidOf({ ...report, excluded: undefined })).toEqual({ decoders: AVOID.decoders });
    // Malformed entries, a v1 answer or no answer avoid nothing.
    expect(avoidOf({ dropped: [null, { backend: 1 }, "x"], excluded: {} })).toEqual({});
    expect(avoidOf({ codecs: { video: [] } })).toEqual({});
    expect(avoidOf(undefined)).toEqual({});
    expect(avoidExtra(report)).toEqual({ avoid: AVOID });
    expect(avoidExtra({ codecs: [], encoders: [] })).toEqual({});
  });
});

type Prepared = { extra: Record<string, unknown> };
const run = (k: { prepare?: unknown }, params: unknown): Promise<Prepared> =>
  Effect.runPromise(
    (k.prepare as (ctx: unknown) => Effect.Effect<Prepared, FinError>)({
      job: { id: "j1", params },
      attempt: 1,
      open: () => Effect.die(0),
      // The engine's materialiser (#327): its grants never reach the kind's extra.
      materialise: () => Effect.succeed({ reads: ["/granted"], absent: [] }),
    }),
  );

function serverData(): { sd: string; jobsRoot: string } {
  const sd = realpathSync(mkdtempSync(join(tmpdir(), "fin-avoid-")));
  mkdirSync(join(sd, "fonts"));
  const jobsRoot = join(sd, "jobs");
  mkdirSync(join(jobsRoot, "j1"), { recursive: true });
  return { sd, jobsRoot };
}

const onBranch = () => Effect.succeed({ rev: 1, fingerprint: "fp", legacy: {} }) as never;

describe("each kind's prepare hands it to the worker", () => {
  for (const [name, r, want] of [
    ["a report that left backends out", report, { avoid: AVOID }],
    ["no report yet", undefined, {}],
  ] as const) {
    test(`media.look, ${name}`, async () => {
      const { sd, jobsRoot } = serverData();
      const k = mediaLookKind({
        serverData: sd,
        jobsRoot,
        projects: { prepareMediaJob: () => Effect.succeed({ rev: 3, planSamples: [], legacy: {} }), dirOf: () => undefined },
        proxy: { cache: () => undefined, report: () => r },
      });
      const out = await run(k, { timeline: "tl1", at: ["0"], outName: "look", projectId: "p", branch: "main" });
      expect(out.extra.avoid).toEqual((want as { avoid?: unknown }).avoid);
    });

    test(`media.probeDeep, ${name}`, async () => {
      const { sd, jobsRoot } = serverData();
      const k = mediaProbeDeepKind({ serverData: sd, jobsRoot, projects: { onBranch }, report: () => r });
      const out = await run(k, { asset: "a1", fingerprint: "fp", projectId: "p" });
      expect(out.extra).toEqual({ rev: 1, ...want });
    });

    test(`media.thumbs, ${name}`, async () => {
      const { sd, jobsRoot } = serverData();
      const k = mediaThumbsKind({ serverData: sd, jobsRoot, projects: { onBranch }, cache: () => undefined, report: () => r });
      const out = await run(k, { asset: "a1", fingerprint: "fp", projectId: "p", key: "k", decoderClass: "software", mode: { thumbs: { times: ["0"], maxSide: 64 } } });
      expect(out.extra).toEqual({ rev: 1, ...want });
    });

    test(`media.proxy, ${name} (an asset and a library file)`, async () => {
      const { sd, jobsRoot } = serverData();
      const k = mediaProxyKind({ serverData: sd, jobsRoot, projects: { onBranch }, cache: () => undefined, report: () => r });
      const asset = await run(k, { fingerprint: "fp", tier: "540", codec: "av1", decoderClass: "software", key: "k", asset: "a1", projectId: "p" });
      expect(asset.extra).toEqual({ rev: 1, ...want });
      const file = await run(k, { fingerprint: "fp", tier: "540", codec: "av1", decoderClass: "software", key: "k", file: { library: "l", input: "library:l", root: sd, rel: { components: [] }, expect: {}, hydrate: false } });
      expect(file.extra).toEqual({ ...want });
    });
  }
});
