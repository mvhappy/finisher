// Which media kinds `registerMediaKinds` registers under which dependencies, in order (#230 plan
// Task 8): each kind's condition lives in its own module, and this pin is the only test of them
// all together. The `media` family is recorded with the optional hooks it was given, and what
// `media.render` and `media.previewFrames` are handed is pinned field by field.
import { testHooks } from "@finisher/fin-node";
import { Effect } from "effect";
import { describe, expect, expectTypeOf, test } from "vitest";
import type { FamilySpec, KindRegistry, KindSpec } from "../src/jobs/kinds.ts";
import type { MediaKindDeps } from "../src/jobs/kinds/media.look.ts";
import { previewFramesKindDeps } from "../src/jobs/kinds/media.previewFrames.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { type RenderKindDeps, renderKindDeps } from "../src/jobs/kinds/media.render.ts";

type Entry = string | { readonly family: string; readonly hooks: ReadonlyArray<string> };

/** Records `registerFamily` and `registerKind` calls, in order. */
function recording(): { readonly registry: KindRegistry; readonly log: Entry[] } {
  const log: Entry[] = [];
  const registry = {
    registerFamily: (f: FamilySpec) => log.push({ family: f.family, hooks: (["warmReads", "spawnExtras", "onCall"] as const).filter((h) => f[h] !== undefined) }),
    registerKind: (k: KindSpec) => log.push(`${k.kind}@${k.version}`),
  } as unknown as KindRegistry;
  return { registry, log };
}

const registered = (deps: Omit<Partial<MediaKindDeps>, "projects"> & { readonly projects?: Partial<MediaKindDeps["projects"]> }): Entry[] => {
  const { registry, log } = recording();
  const projects = { prepareMediaJob: () => Effect.die("unused"), dirOf: () => undefined, ...deps.projects };
  registerMediaKinds(registry, { serverData: "/sd", ...deps, projects } as MediaKindDeps);
  return log;
};

const unused = () => Effect.die("unused");
const proxy = { cache: () => undefined, report: () => undefined };
const checks = { svgChecks: {} as never, templateChecks: {} as never, shaderCache: {} as never };
const matteReads = { snapshot: unused, commit: unused, txGet: unused, branches: unused, ensure: unused, resolveBranch: unused, on: unused };
const full = {
  proxy,
  ...checks,
  templateJobs: {} as never,
  renderHooks: {} as never,
  exportsSwept: Promise.resolve(),
  mediaProbes: {} as never,
  projects: { onBranch: unused, rootsOf: () => undefined, ...matteReads },
};

const family = (...hooks: string[]) => ({ family: "media", hooks: ["warmReads", ...hooks] });
const base = ["media.look@1", "media.capabilities@2", "media.encoderQuality@1", "media.probe@1", "media.exportCheck@1"];
const producer = testHooks === undefined ? [] : ["media.testMatteProducer@1"];
const onBranchProxy = ["media.probeDeep@1", "media.proxy@1", "media.thumbs@1", "media.frames@1", "media.previewFrames@1", "media.pcm@1", "media.waveform@1", "media.listen@1", "media.render@1"];

describe("media kinds", () => {
  test("registered_media_kinds_pin", () => {
    expect(registered({})).toEqual([family(), ...base, ...producer]);
    expect(registered({ proxy })).toEqual([family(), ...base, "media.previewFrames@1", ...producer]);
    expect(registered({ shaderCache: {} as never })).toEqual([family("spawnExtras"), ...base, "media.shaderCache@1", ...producer]);
    expect(registered({ svgChecks: {} as never })).toEqual([family(), ...base, "media.svgCheck@2", ...producer]);
    expect(registered({ proxy, ...checks })).toEqual([
      family("spawnExtras"),
      ...base,
      "media.shaderCache@1",
      "media.svgCheck@2",
      "media.templateCheck@2",
      "media.templateSizeCheck@1",
      "media.previewFrames@1",
      ...producer,
    ]);
    expect(registered(full)).toEqual([
      family("spawnExtras", "onCall"),
      ...base,
      "media.shaderCache@1",
      "media.svgCheck@2",
      "media.templateCheck@2",
      "media.templateSizeCheck@1",
      ...onBranchProxy,
      "media.matteEncode@1",
      ...producer,
    ]);
    // The newer conditions: the family's `onCall` wants the template checks and the jobs they
    // list (#238); `media.probeDeep` and `media.render` want `onBranch` alone; `media.matteEncode`
    // every matte read.
    expect(registered({ templateChecks: {} as never, templateJobs: {} as never })).toEqual([family("onCall"), ...base, "media.templateCheck@2", "media.templateSizeCheck@1", ...producer]);
    expect(registered({ templateJobs: {} as never })).toEqual([family(), ...base, ...producer]);
    expect(registered({ projects: { onBranch: unused } })).toEqual([family(), ...base, "media.probeDeep@1", "media.render@1", ...producer]);
    expect(registered({ proxy, projects: { onBranch: unused } })).toEqual([family(), ...base, ...onBranchProxy, ...producer]);
    expect(registered({ projects: { onBranch: unused, ...matteReads } })).toEqual([family(), ...base, "media.probeDeep@1", "media.render@1", "media.matteEncode@1", ...producer]);
    const { resolveBranch: _, ...short } = matteReads;
    expect(registered({ projects: { onBranch: unused, ...short } })).toEqual([family(), ...base, "media.probeDeep@1", "media.render@1", ...producer]);
  });

  // A forwarded dependency dropped from a `register` would still register the kind: these pin what
  // the kind is handed (the values `registerMediaKinds` passed before Task 8).
  const dirOf = () => undefined;
  const onBranch = unused as never;
  const ensure = (() => Effect.die("unused ensure")) as never;
  const fullProxy = { cache: () => undefined, report: () => undefined, checking: () => [], previewRetry: {} as never };
  const every = {
    serverData: "/sd",
    jobsRoot: "/jobs",
    proxy: fullProxy,
    templateJobs: {} as never,
    ...checks,
    renderHooks: {} as never,
    exportsSwept: Promise.resolve(),
    mediaProbes: {} as never,
    projects: { prepareMediaJob: unused, dirOf, onBranch, rootsOf: () => undefined, ...matteReads, ensure },
  } as unknown as MediaKindDeps;

  test("render_kind_deps_pin", () => {
    // Every `RenderKindDeps` field that `MediaKindDeps` also names is forwarded; a field added to
    // both (#778's `mediaProbes`) and not to `renderKindDeps` fails to compile here.
    type Unforwarded = Exclude<Extract<keyof RenderKindDeps, keyof MediaKindDeps>, keyof NonNullable<ReturnType<typeof renderKindDeps>>>;
    expectTypeOf<Unforwarded>().toEqualTypeOf<never>();
    // Exactly these fields: one added to `renderKindDeps` gets its line here.
    expect(renderKindDeps(every)).toStrictEqual({
      serverData: "/sd",
      jobsRoot: "/jobs",
      report: fullProxy.report,
      checking: fullProxy.checking,
      hooks: every.renderHooks,
      swept: every.exportsSwept,
      mediaProbes: every.mediaProbes,
      // The checks an export draws SVGs and templates with, and its size questions' listing (6E Task 19).
      svgChecks: every.svgChecks,
      templateChecks: every.templateChecks,
      templateJobs: every.templateJobs,
      // The registry's open on demand: a rerun after a restart commits a project no client reopened (#863).
      projects: { onBranch, dirOf, ensure },
    });
    expect(renderKindDeps({ serverData: "/sd", projects: { prepareMediaJob: unused, dirOf, onBranch } })).toStrictEqual({ serverData: "/sd", projects: { onBranch, dirOf } });
    expect(renderKindDeps({ ...every, projects: { prepareMediaJob: unused, dirOf } })).toBeUndefined();
  });

  test("preview_frames_kind_deps_pin", () => {
    expect(previewFramesKindDeps(every)).toStrictEqual({ ...every, report: fullProxy.report, previewRetry: fullProxy.previewRetry, cache: fullProxy.cache });
    const noRetry = { ...every, proxy: { cache: () => undefined, report: () => undefined } };
    expect(previewFramesKindDeps(noRetry)).toStrictEqual({ ...noRetry, report: noRetry.proxy.report, cache: noRetry.proxy.cache });
    const { proxy: _, ...noProxy } = every;
    expect(previewFramesKindDeps(noProxy)).toBeUndefined();
  });
});
