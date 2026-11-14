// `asset.probe {as: matte}` (6D plan Task 4, Decision 22): a video file probed as a matte
// answers kind `matte` with the file's video stream (audio ignored); a file with no video is
// refused. Probed through `probeFor`, as the handler does, with the real fin-node probe.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type FinError, FinRpcs, type Principal, type Probe } from "@finisher/contracts";
import { testHooks } from "@finisher/fin-node";
import { Effect, Schema } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { probeFor } from "../src/probe.ts";
import { makeAv1Fixture } from "./support/media.ts";

let work: string;
let clip: string;
/** An unrestricted principal: the probe opens the path as `asset.probe` does for it. */
const LOCAL = { kind: "local", id: "local", human: true, projects: "*", scopes: [] } as unknown as Principal;
const projects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_: string, b: string) => Effect.succeed(b), branches: () => Effect.succeed([]) } as unknown as ChainProjects;

beforeAll(() => {
  work = mkdtempSync(join(tmpdir(), "fin-asset-probe-"));
  clip = join(work, "alpha.mp4");
  makeAv1Fixture(clip);
}, 600_000);
afterAll(() => rmSync(work, { recursive: true, force: true }));

const run = (path: string, as?: "matte") => Effect.runPromise(probeFor(LOCAL, projects, "p1", path, as));
const fail = (path: string, as?: "matte") => Effect.runPromise(Effect.flip(probeFor(LOCAL, projects, "p1", path, as))) as Promise<FinError>;

describe("asset.probe as matte", () => {
  test("asset_probe_as_matte", async () => {
    const media = await run(clip);
    expect(media.kind).toBe("media");
    const matte: Probe = await run(clip, "matte");
    expect(matte.kind).toBe("matte");
    expect(matte.video).toEqual(media.video);
    expect(matte.duration).toEqual(media.duration);
    expect(matte.audio).toBeUndefined();
    expect(matte.fingerprint).toBe(media.fingerprint);
  }, 60_000);

  test("a file with no video is not a matte", async () => {
    const png = join(work, "still.png");
    testHooks!.writeFixture("png", png);
    const e = await fail(png, "matte");
    expect(e.code).toBe("UNSUPPORTED_CONTAINER");
    expect((e.details as { reason: string }).reason).toBe("a matte is a video file");
    // Without `as`, the same file is the image it is.
    expect((await run(png)).kind).toBe("image");
  });

  test("the payload takes as: matte and nothing else", () => {
    const decode = (payload: unknown) => Schema.decodeUnknownExit(FinRpcs.requests.get("asset.probe")!.payloadSchema as Schema.Codec<unknown>)(payload)._tag;
    expect(decode({ projectId: "p", path: "/m/a.mp4", as: "matte" })).toBe("Success");
    expect(decode({ projectId: "p", path: "/m/a.mp4" })).toBe("Success");
    expect(decode({ projectId: "p", path: "/m/a.mp4", as: "media" })).toBe("Failure");
  });
});
