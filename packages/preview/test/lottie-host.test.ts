import { describe, expect, it } from "vitest";
import { LottieHost, type LottieJob } from "../src/lottie/host.ts";
import { LOTTIE_CLIENT, lottieSource } from "../src/provider.ts";
import type { RasterWorkerLike } from "../src/raster-host.ts";

// The Lottie worker's host (6F Task 17): behind `lottie/client.json`, only behind a passing
// verdict of the bytes, one worker per player replaced after a crash or a deadline.

/** A fake Lottie worker: answers `ready`, then each draw by `answer` (`"trap"`, `"hang"` or a reply). */
function fakeWorker(log: unknown[], answer: (m: Record<string, unknown>) => unknown): RasterWorkerLike {
  const w: RasterWorkerLike = {
    onmessage: null,
    onerror: null,
    postMessage: (m) => {
      log.push(m);
      const msg = m as Record<string, unknown>;
      const a = msg.init === true ? { ready: true } : answer(msg);
      queueMicrotask(() => {
        if (a === "trap") w.onerror?.({ message: "unreachable" });
        else if (a !== "hang") w.onmessage?.({ data: a });
      });
    },
    terminate: () => log.push("terminate"),
  };
  return w;
}

const frame = { width: 2, height: 1, display: { width: 2, height: 1 }, frame: 0, rgba: new Uint8Array(8) };
const job = (verdict: LottieJob["verdict"], fetched: { n: number }): LottieJob => ({
  layer: "g1",
  asset: "lt1",
  ...(verdict === undefined ? {} : { verdict }),
  bytes: async () => {
    fetched.n++;
    return new Uint8Array([1, 2, 3]);
  },
  draw: { graphic: "{}", scale: 1, pins: "{}" },
});
/** A stand-in for the compiled main build (the fake worker never instantiates it). */
const MODULE = {} as WebAssembly.Module;
const pass = { state: "pass" as const, blake3: "b".repeat(64), side: 1024 };

describe("the Lottie host", () => {
  it("lottie_client_follows_the_pair_lock", async () => {
    // `lottie/client.json` is on since Task 18 recorded a passing pair (`third_party/lottie-pair.json`,
    // `check-lottie-pair.mjs`); switched off, no worker starts and the layer is the server's raster.
    expect(LOTTIE_CLIENT).toBe(true);
    expect([lottieSource(), lottieSource(false), lottieSource(true)]).toEqual(["client", "server", "client"]);
    let spawned = 0;
    const h = new LottieHost({ enabled: false, module: MODULE, spawn: () => (spawned++, fakeWorker([], () => "hang")) });
    const r = await h.draw(job(pass, { n: 0 }));
    expect(r).toMatchObject({ ok: false, error: { code: "LAYER_UNAVAILABLE", details: { reason: "lottieUnmeasured", asset: "lt1" } } });
    expect(spawned).toBe(0);
  });

  it("template_unchecked_never_reaches_the_worker", async () => {
    let spawned = 0;
    const h = new LottieHost({ enabled: true, module: MODULE, spawn: () => (spawned++, fakeWorker([], () => "hang")) });
    const fetched = { n: 0 };
    for (const v of [undefined, { state: "checking" as const, blake3: "c" }, { state: "fail" as const, blake3: "c", code: "TEMPLATE_INVALID" }]) {
      const r = await h.draw(job(v, fetched));
      expect(r).toMatchObject({ ok: false, error: { code: "TEMPLATE_UNCHECKED", details: { reason: "noVerdict", asset: "lt1", retryable: v?.state !== "fail" } } });
    }
    expect([spawned, fetched.n]).toEqual([0, 0]);
  });

  it("bytes_once_and_crash_contained", async () => {
    const log: unknown[] = [];
    let mode: "ok" | "trap" | "hang" = "ok";
    let spawned = 0;
    const h = new LottieHost({ enabled: true, module: MODULE, deadlineMs: 50, spawn: () => (spawned++, fakeWorker(log, (m) => (mode === "ok" ? { id: m.id, ok: true, frame } : mode))) });
    const fetched = { n: 0 };
    expect(await h.draw(job(pass, fetched))).toMatchObject({ ok: true, frame: { width: 2 } });
    expect(await h.draw(job(pass, fetched))).toMatchObject({ ok: true });
    // The template's bytes went once, named by the pass's BLAKE3, which the worker checks them against.
    expect(fetched.n).toBe(1);
    const draws = log.filter((m) => typeof m === "object" && m !== null && "id" in m) as unknown as { template: { key: string; verdict: string; bytes?: Uint8Array } }[];
    expect(draws.map((d) => [d.template.key, d.template.verdict, d.template.bytes !== undefined])).toEqual([
      [pass.blake3, pass.blake3, true],
      [pass.blake3, pass.blake3, false],
    ]);
    mode = "trap";
    expect(await h.draw(job(pass, fetched))).toMatchObject({ ok: false, error: { code: "LAYER_UNAVAILABLE", details: { reason: "rasterWorkerCrashed", layer: "g1", cause: "trap" } } });
    mode = "hang";
    expect(await h.draw(job(pass, fetched))).toMatchObject({ ok: false, error: { details: { reason: "rasterWorkerCrashed", cause: "timeout" } } });
    mode = "ok";
    // A fresh worker, given the bytes again.
    expect(await h.draw(job(pass, fetched))).toMatchObject({ ok: true });
    expect([spawned, fetched.n, log.filter((m) => m === "terminate").length]).toEqual([3, 3, 2]);
    // Every worker got the host's compiled module, never a fetch of its own.
    expect(log.filter((m) => typeof m === "object" && m !== null && "init" in m).map((m) => (m as unknown as { module: unknown }).module)).toEqual([MODULE, MODULE, MODULE]);
  });
});

describe("the Lottie host's owner", () => {
  it("closed_host_refuses_draws", async () => {
    const log: unknown[] = [];
    let spawned = 0;
    const h = new LottieHost({ enabled: true, module: MODULE, spawn: () => (spawned++, fakeWorker(log, () => "hang")) });
    const fetched = { n: 0 };
    // A draw in flight when the owner closes the host settles (never hangs), as closed.
    const inFlight = h.draw(job(pass, fetched));
    await new Promise((r) => setTimeout(r, 10));
    h.close();
    h.close();
    expect(await inFlight).toMatchObject({ ok: false, error: { code: "INTERNAL", details: { reason: "closed", where: "lottieHost" } } });
    // Closed for good: no worker starts again, and each later draw is refused at once.
    expect(await h.draw(job(pass, fetched))).toMatchObject({ ok: false, error: { code: "INTERNAL", details: { reason: "closed" } } });
    expect([spawned, log.filter((m) => m === "terminate").length]).toEqual([1, 1]);
  });

  it("template_bytes_failure_is_the_layers_answer", async () => {
    const h = new LottieHost({ enabled: true, module: MODULE, spawn: () => fakeWorker([], (m) => ({ id: m.id, ok: true, frame })) });
    const failing = (e: unknown): LottieJob => ({ ...job(pass, { n: 0 }), bytes: () => Promise.reject(e) });
    // A refusal the fetch answered is passed on; anything else is the look's unreadable original.
    const refusal = { code: "NOT_FOUND", message: "no such capability", details: {} };
    expect(await h.draw(failing(refusal))).toMatchObject({ layer: "g1", ok: false, error: refusal });
    expect(await h.draw(failing(new TypeError("network down")))).toMatchObject({ layer: "g1", ok: false, error: { code: "ORIGINALS_MISSING", details: { asset: "lt1", reason: "io" } } });
    // The host goes on.
    expect(await h.draw(job(pass, { n: 0 }))).toMatchObject({ ok: true });
  });
});

