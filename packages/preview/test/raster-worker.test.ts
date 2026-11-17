import { Worker } from "node:worker_threads";
import { afterEach, describe, expect, it, vi } from "vitest";
import { RASTER_DEADLINE_MS, type RasterWorkerLike, rasterSvgLayers, type SvgLayerJob } from "../src/raster-worker.ts";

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
});
