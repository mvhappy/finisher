// 6D: the media GPU adapter is pinned by identity. The first `media.capabilities` answer (the
// worker's probe: the best of up to three enumerations) names the adapter, and `finisherd` passes
// it to every later media worker as `FIN_GPU_ADAPTER` (as the `hwenc` pool is sized from the same
// answer), so a worker whose enumeration dropped the dGPU refuses instead of drawing on the iGPU.
import type { JobView } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { FAMILY_ENV, makeKindRegistry } from "../src/jobs/kinds.ts";
import { MEDIA_FAMILY, registerMediaFamily } from "../src/jobs/kinds/media.look.ts";
import { spawnRequest, type Worker } from "../src/jobs/warm-worker.ts";
import { adapterPin, mediaCapabilities } from "../src/media/caps.ts";

const OWNER = { kind: "person", id: "p1" } as const;

const gpu = (over: Record<string, unknown> = {}) => ({
  backend: "dx12",
  deviceType: "DiscreteGpu",
  name: "AMD Radeon RX 9070 XT",
  vendor: 0x1002,
  device: 0x7550,
  driverMajor: 32,
  software: false,
  adaptersSeen: 3,
  pick: "preferredType",
  pinned: true,
  pinSource: "probe",
  ...over,
});

const answer = (g: unknown) => ({ codecs: { video: [] }, gpu: g, worker: { version: "0", renderVersion: 2, sandbox: "none" } });

/** A registry with the media family, and an engine answering `media.capabilities` with `result`. */
function setup(result: unknown) {
  const kinds = makeKindRegistry();
  registerMediaFamily(kinds);
  const retired: string[] = [];
  const job = { id: "j1" } as JobView;
  const engine = {
    kinds,
    submit: () => Effect.succeed(job),
    wait: () => Effect.succeed([{ ...job, state: "succeeded", result } as unknown as JobView]),
    retireWarm: (family: string, match: (key: string) => boolean) => {
      if (match("any")) retired.push(family);
      return 1;
    },
  };
  return { kinds, engine, retired };
}

/** The environment a warm media worker of `kinds` is spawned with. */
function warmEnv(kinds: ReturnType<typeof makeKindRegistry>): Record<string, string> {
  const family = kinds.family(MEDIA_FAMILY);
  if (family === undefined) throw new Error("no media family");
  const w = { family, key: "", program: family.program, dir: "/w", reads: [] } as unknown as Worker;
  return { ...spawnRequest(w, kinds.familyEnv(MEDIA_FAMILY)).env };
}

const saved = process.env.FIN_GPU_ADAPTER;
afterEach(() => {
  if (saved === undefined) delete process.env.FIN_GPU_ADAPTER;
  else process.env.FIN_GPU_ADAPTER = saved;
});

describe("the media adapter pin", () => {
  test("FIN_GPU_ADAPTER is a variable the media family may take", () => {
    expect(FAMILY_ENV.has("FIN_GPU_ADAPTER")).toBe(true);
    const kinds = makeKindRegistry();
    registerMediaFamily(kinds);
    expect(kinds.family(MEDIA_FAMILY)?.env).toContain("FIN_GPU_ADAPTER");
    // Only a listed variable of a registered family.
    expect(() => kinds.setFamilyEnv(MEDIA_FAMILY, "PATH", "/x")).toThrow(/not one of/);
    expect(() => kinds.setFamilyEnv("nosuch", "FIN_GPU_ADAPTER", "dx12:1:2")).toThrow(/unknown family/);
  });

  test("the pin is the answer's adapter, never a software one", () => {
    expect(adapterPin(answer(gpu()))).toBe("dx12:1002:7550");
    expect(adapterPin(answer(gpu({ backend: "vulkan", vendor: 0x10de, device: 0x2684 })))).toBe("vulkan:10de:2684");
    expect(adapterPin(answer(gpu({ software: true })))).toBeUndefined();
    expect(adapterPin(answer(null))).toBeUndefined();
    expect(adapterPin({})).toBeUndefined();
    expect(adapterPin(answer(gpu({ vendor: "x" })))).toBeUndefined();
  });

  test("the media family env gains the pin after capabilities, and warm workers are renewed", async () => {
    delete process.env.FIN_GPU_ADAPTER;
    const { kinds, engine, retired } = setup(answer(gpu()));
    expect(warmEnv(kinds).FIN_GPU_ADAPTER).toBeUndefined();
    await Effect.runPromise(mediaCapabilities({ engine })(OWNER));
    expect(warmEnv(kinds).FIN_GPU_ADAPTER).toBe("dx12:1002:7550");
    expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({ FIN_GPU_ADAPTER: "dx12:1002:7550" });
    // The workers spawned before the pin (the probe's own among them) go, so every later look
    // runs pinned.
    expect(retired).toEqual([MEDIA_FAMILY]);
  });

  test("an operator's FIN_GPU_ADAPTER wins, and none turns the host pin off", async () => {
    for (const own of ["vulkan:10de:2684", "none"]) {
      process.env.FIN_GPU_ADAPTER = own;
      const { kinds, engine, retired } = setup(answer(gpu({ pinSource: "env" })));
      await Effect.runPromise(mediaCapabilities({ engine })(OWNER));
      expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({});
      expect(warmEnv(kinds).FIN_GPU_ADAPTER).toBe(own);
      expect(retired).toEqual([]);
    }
  });

  test("a software or missing GPU pins nothing", async () => {
    delete process.env.FIN_GPU_ADAPTER;
    for (const g of [gpu({ software: true, pinned: false, pinSource: "none" }), null]) {
      const { kinds, engine, retired } = setup(answer(g));
      await Effect.runPromise(mediaCapabilities({ engine })(OWNER));
      expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({});
      expect(retired).toEqual([]);
    }
  });
});
