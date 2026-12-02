// #981: `MixerCore.#watch` reports `PREVIEW_STALLED {what: audio, reason: underrun}` with `millis`
// equal to the stall's full cumulative length across quanta while keeping notice rate limiting by
// `STALL_SPACING`.
import { describe, expect, it } from "vitest";
import { PcmSpan, RATE } from "../src/audio/pcm-ring.ts";
import { MixerCore, QUANTUM, STALL_SPACING, type StallNotice } from "../src/audio/worklet.ts";
import { fakeMixer } from "./support/fake-mixer.ts";

interface Harness {
  core: MixerCore;
  stalls: Array<{ quantum: number; notice: StallNotice }>;
  step(quanta: number): void;
  dry(): void;
  filled(): void;
}

/**
 * Sets up a `MixerCore` over `fakeMixer()` with `itemCount` overlapping active items on one asset.
 * Each underrun quantum misses `itemCount * QUANTUM` frames (1 item = 128 frames ≈ 2.67 ms;
 * 2 items = 256 frames ≈ 5.33 ms).
 */
function setup(itemCount: number): Harness {
  const span = PcmSpan.create(2, 20 * RATE);
  const ones = new Float32Array(20 * RATE).fill(0.25);
  span.append([ones, ones], 20 * RATE);
  const items = Array.from({ length: itemCount }, (_, i) => ({
    item: `c${i + 1}`,
    track: `t${i + 1}`,
    asset: "a1",
    from: "0",
    to: "120",
    sourceFrom: "0",
    speed: "1",
  }));
  const core = new MixerCore(fakeMixer());
  const stalls: Array<{ quantum: number; notice: StallNotice }> = [];
  let q = 0;
  core.onStall = (notice) => stalls.push({ quantum: q, notice });
  core.load(JSON.stringify({ from: "0", to: "120", items }), [{ asset: "a1", channels: 2, spans: [span] }]);
  const l = new Float32Array(QUANTUM);
  const r = new Float32Array(QUANTUM);
  return {
    core,
    stalls,
    step(quanta: number) {
      for (let i = 0; i < quanta; i++) {
        q++;
        core.quantum(l, r);
      }
    },
    // Seek past what the ring holds so every active item underruns.
    dry() {
      core.seek(40 * RATE);
    },
    // Seek back into the filled ring so every active item is served.
    filled() {
      core.seek(0);
    },
  };
}

const spacingQuanta = Math.ceil(STALL_SPACING / QUANTUM);

describe("MixerCore underrun stall millis (#981)", () => {
  it("reports_full_stall_length_for_94_quanta_at_256_frames_per_quantum", () => {
    // 2 overlapping items × 128 frames = 256 underrun frames per quantum (5.33 ms/quantum).
    // 94 quanta ≈ 501.33 ms of underrun.
    const h = setup(2);
    const n = 94;
    const perQuantum = 2 * QUANTUM;
    h.dry();
    h.step(n);
    h.filled();
    // Advance past the end of the STALL_SPACING window so the closing notice fires.
    h.step(spacingQuanta + 2);

    expect(h.stalls.length).toBeGreaterThanOrEqual(2);
    for (let i = 1; i < h.stalls.length; i++) {
      expect((h.stalls[i]!.quantum - h.stalls[i - 1]!.quantum) * QUANTUM).toBeGreaterThanOrEqual(STALL_SPACING);
    }
    const last = h.stalls.at(-1)!.notice;
    expect(last.code).toBe("PREVIEW_STALLED");
    expect(last.details).toEqual({ what: "audio", reason: "underrun", millis: (n * perQuantum) / 48 });
    expect(last.details.millis).toBeCloseTo(501.33, 2);

    // No extra notices once playback stays clean.
    const count = h.stalls.length;
    h.step(spacingQuanta * 2);
    expect(h.stalls).toHaveLength(count);
  });

  it("reports_full_stall_length_for_188_quanta_at_128_frames_per_quantum", () => {
    // 1 item × 128 frames per quantum: 188 quanta ≈ 501.33 ms of underrun.
    const h = setup(1);
    const n = 188;
    h.dry();
    h.step(n);
    h.filled();
    h.step(spacingQuanta + 2);

    for (let i = 1; i < h.stalls.length; i++) {
      expect((h.stalls[i]!.quantum - h.stalls[i - 1]!.quantum) * QUANTUM).toBeGreaterThanOrEqual(STALL_SPACING);
    }
    const millis = h.stalls.map((s) => s.notice.details.millis);
    // Each successive notice reports a strictly larger running total up to the full stall length.
    for (let i = 1; i < millis.length; i++) expect(millis[i]!).toBeGreaterThan(millis[i - 1]!);
    expect(millis.at(-1)).toBeCloseTo((n * QUANTUM) / 48, 5);
    expect(millis.at(-1)).toBeCloseTo(501.33, 2);
  });

  it("single_quantum_underrun_still_reports_one_quantum_with_no_closing_notice", () => {
    const h2 = setup(2);
    h2.dry();
    h2.step(1);
    h2.filled();
    h2.step(spacingQuanta * 2);
    expect(h2.stalls).toHaveLength(1);
    expect(h2.stalls[0]!.notice.details).toEqual({ what: "audio", reason: "underrun", millis: (2 * QUANTUM) / 48 });
    expect(h2.stalls[0]!.notice.details.millis).toBeCloseTo(5.33, 2);

    const h1 = setup(1);
    h1.dry();
    h1.step(1);
    h1.filled();
    h1.step(spacingQuanta * 2);
    expect(h1.stalls).toHaveLength(1);
    expect(h1.stalls[0]!.notice.details).toEqual({ what: "audio", reason: "underrun", millis: QUANTUM / 48 });
    expect(h1.stalls[0]!.notice.details.millis).toBeCloseTo(2.67, 2);
  });

  it("emits_one_closing_notice_when_a_short_multi_quantum_stall_ends_inside_the_window", () => {
    const h = setup(1);
    const n = 18; // 48 ms < STALL_SPACING (100 ms)
    h.dry();
    h.step(n);
    h.filled();
    // Before the spacing window ends, only the opening notice has fired.
    h.step(spacingQuanta - n);
    expect(h.stalls).toHaveLength(1);
    expect(h.stalls[0]!.notice.details.millis).toBeCloseTo(QUANTUM / 48, 5);

    // Crossing STALL_SPACING emits one closing notice with the full 18-quantum stall length.
    h.step(2);
    expect(h.stalls).toHaveLength(2);
    expect(h.stalls[1]!.notice.details.millis).toBeCloseTo((n * QUANTUM) / 48, 5);

    // Staying clean emits nothing more.
    h.step(spacingQuanta * 2);
    expect(h.stalls).toHaveLength(2);
  });

  it("resets_the_running_total_between_separate_stall_episodes_and_on_load", () => {
    const h = setup(1);
    h.dry();
    h.step(10);
    h.filled();
    // Let the first stall close out and a full spacing window elapse cleanly.
    h.step(spacingQuanta * 2);
    expect(h.stalls).toHaveLength(2);
    expect(h.stalls[1]!.notice.details.millis).toBeCloseTo((10 * QUANTUM) / 48, 5);

    // A second, independent 1-quantum stall reports only its own length.
    h.dry();
    h.step(1);
    h.filled();
    h.step(spacingQuanta * 2);
    expect(h.stalls).toHaveLength(3);
    expect(h.stalls[2]!.notice.details.millis).toBeCloseTo(QUANTUM / 48, 5);

    // Unreported underrun frames before a plan reload do not leak into the new plan.
    h.dry();
    h.step(5);
    expect(h.stalls).toHaveLength(4);
    const span = PcmSpan.create(2, 20 * RATE);
    const ones = new Float32Array(20 * RATE).fill(0.25);
    span.append([ones, ones], 20 * RATE);
    h.core.load(
      JSON.stringify({ from: "0", to: "120", items: [{ item: "c1", track: "t1", asset: "a1", from: "0", to: "120", sourceFrom: "0", speed: "1" }] }),
      [{ asset: "a1", channels: 2, spans: [span] }],
    );
    h.step(spacingQuanta * 2);
    expect(h.stalls).toHaveLength(4);
  });
});
