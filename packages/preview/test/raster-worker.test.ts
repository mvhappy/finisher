import { Worker } from "node:worker_threads";
import { afterEach, describe, expect, it, vi } from "vitest";
import { RASTER_DEADLINE_MS, type RasterWorkerLike, rasterSvgLayers, type SvgLayerJob } from "../src/raster-host.ts";

/** The host module, which the render and Lottie workers import (review S3: no side effects). */
const HOST = new URL("../src/raster-host.ts", import.meta.url).href;

// The raster worker (6F Decision 16): SVG layers in a throwaway worker per batch, a 5 s deadline
// per layer; a trap or a deadline is `LAYER_UNAVAILABLE {reason: rasterWorkerCrashed}` for that
// layer only, the batch goes on in a fresh worker, and every worker is gone after the batch.

const job = (layer: string, first: string): SvgLayerJob => ({ layer, bytes: new TextEncoder().encode(`${first}<svg/>`), scale: 1 });

/** A real `worker_threads` worker of the trap fixture, as the host's `RasterWorkerLike`. */
function nodeWorker(spawned: Worker[]): RasterWorkerLike {
  const w = new Worker(new URL("./fixtures/raster-worker-trap.ts", import.meta.url));
  spawned.push(w);
  const like: RasterWorkerLike = {
    onmessage: null,
    onerror: null,
    postMessage: (m, transfer) => w.postMessage(m, transfer as never),
    terminate: () => void w.terminate(),
  };
  w.on("message", (data: unknown) => like.onmessage?.({ data }));
  w.on("error", (e: unknown) => like.onerror?.(e));
  return like;
}

afterEach(() => {
  vi.useRealTimers();
});

describe("the raster worker", () => {
  it("raster_worker_trap_kills_only_that_worker", async () => {
    const spawned: Worker[] = [];
    const exited: number[] = [];
    const results = await rasterSvgLayers([job("a", "<"), job("trap", "T"), job("b", "<"), job("unchecked", "E"), job("c", "<")], {
      spawn: () => {
        const w = nodeWorker(spawned);
        spawned.at(-1)?.on("exit", (code) => exited.push(code));
        return w;
      },
    });
    expect(results.map((r) => [r.layer, r.ok])).toEqual([
      ["a", true],
      ["trap", false],
      ["b", true],
      ["unchecked", false],
      ["c", true],
    ]);
    const trap = results[1];
    expect(trap?.ok === false && trap.error).toMatchObject({ code: "LAYER_UNAVAILABLE", details: { reason: "rasterWorkerCrashed", layer: "trap", cause: "trap" } });
    // A refusal is the raster's own answer, not a crash: the worker was kept for it.
    const unchecked = results[3];
    expect(unchecked?.ok === false && unchecked.error).toMatchObject({ code: "LAYER_UNAVAILABLE", details: { reason: "svgUnchecked" } });
    const b = results[2];
    expect(b?.ok === true && [b.raster.width, b.raster.display, [...b.raster.rgba]]).toEqual([1, { width: 8, height: 8 }, [1, 2, 3, 4]]);
    // One worker until the trap, one after it; both gone once the batch is done.
    expect(spawned).toHaveLength(2);
    await vi.waitFor(() => expect(exited).toHaveLength(2));
  });

  it("raster_worker_deadline_5s", async () => {
    expect(RASTER_DEADLINE_MS).toBe(5_000);
    vi.useFakeTimers();
    const workers: Array<RasterWorkerLike & { posted: number; terminated: boolean }> = [];
    const spawn = () => {
      const hang = workers.length === 0;
      const w: RasterWorkerLike & { posted: number; terminated: boolean } = {
        posted: 0,
        terminated: false,
        onmessage: null,
        onerror: null,
        // The first worker hangs on its layer; the second answers at once.
        postMessage(m) {
          if ((m as { init?: boolean }).init === true) {
            queueMicrotask(() => w.onmessage?.({ data: { ready: true } }));
            return;
          }
          w.posted += 1;
          const id = (m as { id: number }).id;
          if (!hang) queueMicrotask(() => w.onmessage?.({ data: { id, ok: true, raster: { width: 2, height: 2, display: { width: 2, height: 2 }, rgba: new Uint8Array(16) } } }));
        },
        terminate() {
          w.terminated = true;
        },
      };
      workers.push(w);
      return w;
    };
    let settled = false;
    const running = rasterSvgLayers([job("slow", "<"), job("next", "<")], { spawn }).then((r) => {
      settled = true;
      return r;
    });
    await vi.advanceTimersByTimeAsync(RASTER_DEADLINE_MS - 1);
    expect(settled).toBe(false);
    expect(workers[0]?.terminated).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    const results = await running;
    expect(results[0]).toMatchObject({ layer: "slow", ok: false, error: { code: "LAYER_UNAVAILABLE", details: { reason: "rasterWorkerCrashed", cause: "timeout" } } });
    expect(results[1]).toMatchObject({ layer: "next", ok: true });
    expect(workers.map((w) => [w.posted, w.terminated])).toEqual([
      [1, true],
      [1, true],
    ]);
  });

  it("raster_host_installs_no_handler_in_a_worker", async () => {
    // A render or Lottie worker importing the host must not start serving rasters on its scope.
    const w = new Worker(new URL("./fixtures/import-in-worker.ts", import.meta.url), { workerData: { module: HOST } });
    const seen = await new Promise<{ onmessage: string }>((resolve, reject) => {
      w.once("message", resolve);
      w.once("error", reject);
    });
    await w.terminate();
    expect(seen.onmessage).not.toBe("function");
  });

  it("raster_worker_load_not_in_layer_deadline", async () => {
    // A fresh worker fetches and compiles the main build before it can draw: that time is not
    // the first layer's (review S4). The worker answers nothing for 10 s, then draws at once.
    vi.useFakeTimers();
    const terminated: boolean[] = [];
    const spawn = (): RasterWorkerLike => {
      const i = terminated.push(false) - 1;
      const born = Date.now();
      const w: RasterWorkerLike = {
        onmessage: null,
        onerror: null,
        postMessage(m) {
          const reply = (data: unknown) => setTimeout(() => w.onmessage?.({ data }), Math.max(0, born + 10_000 - Date.now()));
          if ((m as { init?: boolean }).init === true) reply({ ready: true });
          else reply({ id: (m as { id: number }).id, ok: true, raster: { width: 1, height: 1, display: { width: 1, height: 1 }, rgba: new Uint8Array(4) } });
        },
        terminate() {
          terminated[i] = true;
        },
      };
      return w;
    };
    const running = rasterSvgLayers([job("first", "<"), job("second", "<")], { spawn });
    await vi.advanceTimersByTimeAsync(10_100);
    const results = await running;
    expect(results.map((r) => [r.layer, r.ok])).toEqual([
      ["first", true],
      ["second", true],
    ]);
    expect(terminated).toEqual([true]);
  });

  it("raster_worker_load_deadline", async () => {
    // A worker that never becomes ready is ended at the load deadline; the batch's remaining
    // layers fail at once with that cause (no new worker, no 30 s each).
    vi.useFakeTimers();
    const { RASTER_LOAD_DEADLINE_MS } = (await import(HOST)) as { RASTER_LOAD_DEADLINE_MS: number };
    expect(RASTER_LOAD_DEADLINE_MS).toBeGreaterThan(RASTER_DEADLINE_MS);
    let spawned = 0;
    const spawn = (): RasterWorkerLike => {
      spawned += 1;
      return { onmessage: null, onerror: null, postMessage() {}, terminate() {} };
    };
    const running = rasterSvgLayers([job("stuck", "<"), job("next", "<"), job("last", "<")], { spawn });
    await vi.advanceTimersByTimeAsync(RASTER_LOAD_DEADLINE_MS);
    const results = await running;
    expect(results.map((r) => [r.layer, r.ok === false && r.error.details.cause])).toEqual([
      ["stuck", "load"],
      ["next", "load"],
      ["last", "load"],
    ]);
    expect(spawned).toBe(1);
  });

  it("raster_worker_load_failure_is_load", async () => {
    // The glue or the module failing to load (the worker's error before `ready`) is `cause: load`,
    // not a layer's trap, and ends the batch's remaining layers at once.
    let spawned = 0;
    const spawn = (): RasterWorkerLike => {
      spawned += 1;
      const w: RasterWorkerLike = {
        onmessage: null,
        onerror: null,
        postMessage() {
          queueMicrotask(() => w.onerror?.({ message: "CompileError: bad module" }));
        },
        terminate() {},
      };
      return w;
    };
    const results = await rasterSvgLayers([job("a", "<"), job("b", "<")], { spawn });
    expect(results.map((r) => [r.layer, r.ok === false && r.error.details.cause])).toEqual([
      ["a", "load"],
      ["b", "load"],
    ]);
    expect(results[0]?.ok === false && results[0].error.details.detail).toMatch(/CompileError/);
    expect(spawned).toBe(1);
  });
});
