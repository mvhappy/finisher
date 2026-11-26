// `asset.probe {as: matte}` (6D plan Task 4, Decision 22): a video file probed as a matte
// answers kind `matte` with the file's video stream (audio ignored); a file with no video is
// refused. Probed through `probeFor`, as the handler does, with the real fin-node probe. An SVG
// whose text names a family the project does not pin is refused (6D Task 14): the families come
// from `media.svgCheck` in a real test-hooks media worker, never from the in-process pre-pass.
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type FinError, FinRpcs, type Principal, type Probe } from "@finisher/contracts";
import { Effect, Schema } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { assetProbe, unpinnedSvgFonts } from "../src/handlers-asset.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { makeSvgChecks, type SvgChecks } from "../src/media/svg-check.ts";
import { probeFor } from "../src/probe.ts";
import { closeTestEngines, type TestEngine, testEngine } from "./support/jobs.ts";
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
afterAll(async () => {
  await closeTestEngines();
  rmSync(work, { recursive: true, force: true });
});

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
    // A 1×1 PNG written here: the test needs no `test-hooks` binary, so it also passes when
    // vitest runs from this package without the root config (6D Task 14 review S3).
    writeFileSync(png, Buffer.from("89504e470d0a1a0a0000000d4948445200000001000000010806000000" + "1f15c4890000000d49444154789c6300010000050001" + "0d0a2db40000000049454e44ae426082", "hex"));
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

describe("asset.probe and SVG fonts", () => {
  const svg = (body: string) => `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32">${body}</svg>`;
  // One engine for the describe: its media family runs `media.svgCheck`.
  let checks: SvgChecks;
  beforeAll(async () => {
    const serverData = mkdtempSync(join(work, "sd-"));
    let t: TestEngine | undefined;
    checks = makeSvgChecks({ serverData, engine: () => t?.engine });
    t = await testEngine({
      serverData,
      register: (r) => registerMediaKinds(r, { serverData, projects: { prepareMediaJob: () => Effect.die("unused"), dirOf: () => undefined }, svgChecks: checks }),
    });
  });
  const pins = (...families: string[]) => ({
    fonts: { pins: Object.fromEntries(families.map((f) => [`${f}|400|normal`, { family: f, weight: 400, italic: false }])) },
  });
  const deps = (project: unknown) => ({
    registry: { ensure: () => Effect.void, snapshot: () => Effect.succeed({ rev: 1, project, generation: { incarnation: "i", n: 0 } }) },
    projects,
    svgChecks: checks,
  });
  const write = (name: string, text: string) => {
    const path = join(work, name);
    writeFileSync(path, text);
    return path;
  };
  const probeWith = (project: unknown, path: string) => Effect.runPromise(assetProbe(deps(project), LOCAL, "p1", path));
  const failWith = (project: unknown, path: string) => Effect.runPromise(Effect.flip(assetProbe(deps(project), LOCAL, "p1", path))) as Promise<FinError>;

  test("asset_probe_unpinned_svg_font_refused", async () => {
    const path = write("title.svg", svg('<text font-family="Inter, sans-serif">Hi</text><text font-family="Roboto Mono">x</text>'));
    // Probed alone (the in-process sniff), the SVG reports no families: only the check knows them.
    expect((await run(path)).svgFonts).toBeUndefined();
    // With a project that pins one of them: refused, naming the other, with the pin fix.
    const e = await failWith(pins("Inter"), path);
    expect(e.code).toBe("FONT_UNPINNED");
    expect(e.details).toEqual({ families: ["Roboto Mono"] });
    expect(e.fix).toContain('fin fonts pin "Roboto Mono"');
    // Both pinned: the probe answers.
    expect((await probeWith(pins("Inter", "Roboto Mono"), path)).kind).toBe("svg");
    // Text with no family has the generic default, which nothing pins.
    const bare = write("bare.svg", svg("<text>Hi</text>"));
    const g = await failWith(pins("Inter"), bare);
    expect(g.details).toEqual({ families: ["serif"] });
    expect(g.fix).toContain("font-family the project pins");
    // No text: nothing to pin.
    expect((await probeWith({}, write("plain.svg", svg('<rect width="4" height="4"/>')))).svgFonts).toBeUndefined();
  });

  test("asset_probe_svg_fonts_on_the_target_branch", async () => {
    const path = write("branch.svg", svg('<text font-family="Inter">Hi</text>'));
    // Inter is pinned on `try-1` only: the probe for that branch answers, for main it refuses.
    const byBranch: Record<string, unknown> = { main: pins(), "try-1": pins("Inter") };
    const asked: string[] = [];
    const registry = {
      ensure: () => Effect.void,
      snapshot: (_: string, branch: string) => {
        asked.push(branch);
        return Effect.succeed({ rev: 1, project: byBranch[branch], generation: { incarnation: "i", n: 0 } });
      },
    };
    const on = (branch?: string) => assetProbe({ registry, projects, svgChecks: checks }, LOCAL, "p1", path, undefined, branch);
    expect((await Effect.runPromise(on("try-1"))).kind).toBe("svg");
    expect((await Effect.runPromise(Effect.flip(on("main")))).code).toBe("FONT_UNPINNED");
    // No branch: main, as `fin` adds on by default.
    expect((await Effect.runPromise(Effect.flip(on()))).code).toBe("FONT_UNPINNED");
    expect(asked).toEqual(["try-1", "main", "main"]);
  });

  test("the payload takes a branch", () => {
    const decode = (payload: unknown) => Schema.decodeUnknownExit(FinRpcs.requests.get("asset.probe")!.payloadSchema as Schema.Codec<unknown>)(payload)._tag;
    expect(decode({ projectId: "p", path: "/m/a.svg", branch: "try-1" })).toBe("Success");
    expect(decode({ projectId: "p", path: "/m/a.svg", branch: 3 })).toBe("Failure");
  });

  test("an unsafe SVG is refused by its check, never parsed in-process", async () => {
    const path = write("bad.svg", svg("<script>alert(1)</script>"));
    // fin-node only sniffs it (6D Decision 13): no size, no refusal.
    const sniffed = await run(path);
    expect([sniffed.kind, sniffed.image]).toEqual(["svg", undefined]);
    const e = await failWith({}, path);
    expect(e.code).toBe("SVG_UNSAFE");
    expect((e.details as { reason: string }).reason).toContain("script");
  });

  test("unpinnedSvgFonts: generic families are never pinned", () => {
    expect(unpinnedSvgFonts({ kind: "svg", fingerprint: "f", size: 1, svgFonts: ["monospace", "A"] }, pins("A", "monospace"))).toEqual(["monospace"]);
  });
});
