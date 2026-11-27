// 6F Task 16 review B1: the worklet audio output (`audio/output.ts`) over a stubbed
// AudioContext, node and render-worker client. A start that a stop or a newer start overtook
// must neither load its plan into the worklet nor resume the context.
import { describe, expect, it } from "vitest";
import { WorkletAudio } from "../src/audio/output.ts";
import { PLAYED, STATUS_BYTES, STATUS_WORDS } from "../src/audio/worklet.ts";

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

function parts() {
  const ctx = { resumes: 0, suspends: 0, currentTime: 10, getOutputTimestamp: () => ({}), resume: async () => void ctx.resumes++, suspend: async () => void ctx.suspends++, close: async () => undefined };
  const posted: Array<{ type: string; sample?: number }> = [];
  const node = { port: { postMessage: (m: { type: string; sample?: number }) => posted.push(m), onmessage: null as unknown }, connect: () => undefined, disconnect: () => undefined };
  const plans: Array<{ t: number; reply: ReturnType<typeof deferred<unknown>> }> = [];
  const sent: unknown[] = [];
  const client = {
    onWorklet: (_m: unknown) => undefined,
    request: (m: { rw: string; t?: number }) => {
      if (m.rw !== "audioPlan") return Promise.resolve(true);
      const reply = deferred<unknown>();
      plans.push({ t: m.t!, reply });
      return reply.promise;
    },
    send: (m: unknown) => void sent.push(m),
  };
  const status = new SharedArrayBuffer(STATUS_BYTES);
  const head = new Int32Array(status, 0, STATUS_WORDS);
  const audio = WorkletAudio.over({ context: ctx as never, node: node as never, module: {} as WebAssembly.Module, status }, { client: client as never, target: () => ({ projectId: "p1", branch: "main", assets: {} }) });
  /** The worklet plays `n` more frames. */
  const play = (n: number) => Atomics.add(head, PLAYED, n);
  return { ctx, posted, plans, audio, play };
}

const tick = () => new Promise((r) => setTimeout(r, 0));

describe("worklet audio output", () => {
  it("a_stop_before_the_plan_lands_keeps_the_audio_stopped", async () => {
    const p = parts();
    const started = p.audio.start("{}", 48_000);
    await tick();
    p.audio.stop();
    p.plans[0]!.reply.resolve([]);
    expect(await started).toBeNaN();
    expect(p.posted.filter((m) => m.type === "plan")).toEqual([]);
    expect(p.ctx.resumes).toBe(0);
  });

  it("a_newer_start_wins_over_an_older_one_answered_later", async () => {
    const p = parts();
    const older = p.audio.start("{}", 48_000);
    await tick();
    const newer = p.audio.start("{}", 96_000);
    await tick();
    // The newer start's plan lands first; the worklet plays it.
    p.plans[1]!.reply.resolve([]);
    await tick();
    p.play(128);
    expect(await newer).toBeCloseTo(10 - 128 / 48_000, 9);
    p.plans[0]!.reply.resolve([]);
    expect(await older).toBeNaN();
    expect(p.posted.filter((m) => m.type === "plan").map((m) => m.sample)).toEqual([96_000]);
    expect(p.ctx.resumes).toBe(1);
  });
});
