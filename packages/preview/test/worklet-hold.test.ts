// #810 (spec 6 §30.7): the `fin-mixer` processor's hold. A paused player keeps its context
// running, so the processor itself goes silent: from the quantum after `hold` it writes zeros,
// its position and its `played` count stand still, and nothing it was sent plays until `run`.
// The processor is registered only in an `AudioWorkletGlobalScope`; here that scope's two names
// are stubbed before the module loads.
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { PcmSpan } from "../src/audio/pcm-ring.ts";

type Processor = { message(m: Record<string, unknown>): void; process(i: Float32Array[][], o: Float32Array[][]): boolean };
let Ctor: new (o: unknown) => Processor;
let PLAYED: number;
let STATUS_BYTES: number;
let STATUS_WORDS: number;

beforeAll(async () => {
  const g = globalThis as Record<string, unknown>;
  g.AudioWorkletProcessor = class {
    readonly port = { postMessage: () => undefined, onmessage: null as unknown };
  };
  g.registerProcessor = (_name: string, c: typeof Ctor) => void (Ctor = c);
  vi.resetModules();
  const w = await import("../src/audio/worklet.ts");
  ({ PLAYED, STATUS_BYTES, STATUS_WORDS } = w);
});

afterAll(() => {
  const g = globalThis as Record<string, unknown>;
  delete g.AudioWorkletProcessor;
  delete g.registerProcessor;
});

describe("the mixer's hold (#810)", () => {
  it("a_held_mixer_is_silent_and_its_position_stands_still_until_run", () => {
    const status = new SharedArrayBuffer(STATUS_BYTES);
    const head = new Int32Array(status, 0, STATUS_WORDS);
    const p = new Ctor({ processorOptions: { status } });
    // Mix-ahead's output span: 0.5 everywhere from timeline sample 0.
    const out = PcmSpan.create(2, 4096);
    const plane = new Float32Array(4096).fill(0.5);
    out.append([plane, plane], 4096);
    p.message({ type: "play", out: out.buffer, at: 0 });
    const quantum = () => {
      const l = new Float32Array(128).fill(9);
      const r = new Float32Array(128).fill(9);
      p.process([], [[l, r]]);
      return { l, r };
    };
    expect(quantum().l[0]).toBe(0.5);
    expect(Atomics.load(head, PLAYED)).toBe(128);
    p.message({ type: "hold" });
    for (let i = 0; i < 3; i++) {
      const q = quantum();
      expect(q.l.every((x) => x === 0) && q.r.every((x) => x === 0)).toBe(true);
    }
    expect(Atomics.load(head, PLAYED)).toBe(128);
    // A seek while held moves the position without playing it.
    p.message({ type: "seek", sample: 1024 });
    expect(quantum().l.every((x) => x === 0)).toBe(true);
    expect(Atomics.load(head, PLAYED)).toBe(128);
    p.message({ type: "run" });
    expect(quantum().l[0]).toBe(0.5);
    expect(Atomics.load(head, PLAYED)).toBe(256);
  });

  it("a_mixer_with_no_hold_message_plays_as_before", () => {
    const status = new SharedArrayBuffer(STATUS_BYTES);
    const head = new Int32Array(status, 0, STATUS_WORDS);
    const p = new Ctor({ processorOptions: { status } });
    const out = PcmSpan.create(2, 512);
    const plane = new Float32Array(512).fill(0.25);
    out.append([plane, plane], 512);
    p.message({ type: "play", out: out.buffer, at: 0 });
    const l = new Float32Array(128);
    p.process([], [[l, new Float32Array(128)]]);
    expect(l[0]).toBe(0.25);
    expect(Atomics.load(head, PLAYED)).toBe(128);
  });
});
