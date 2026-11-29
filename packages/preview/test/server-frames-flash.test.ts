// The macOS glass run's slip (6F Task 24, #810; spec 6 §30.7), reproduced without a display: the
// server-frames provider drives the flash/beep timeline (30 fps, flashes two frames long at
// 0.5 s + k s) at a 60 Hz rAF the way the player does (one draw in flight; a new one when the
// scheduler's frame differs from the one shown), against a server that answers after a fixed
// latency. It reports, per flash, how many refreshes after its due refresh its picture reached the
// surface, and whether the frame drawn then was a stale stand-in.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { frameTime, ServerFrames } from "../src/fallback/server-frames.ts";
import { flashBeep, isFlashFrame } from "../harness/flash-beep.ts";

const TL = flashBeep(); // 12 events, the 12 s timeline at 30 fps
const REFRESH = 1000 / 60;
const frameOfFile = (file: string): number => {
  const [n, d = "1"] = file.split("-")[0]!.split("_");
  return Math.round((Number(n) / Number(d)) * 30);
};

interface Slip {
  event: number;
  /** Refreshes between the refresh the flash was due on and the one it reached. */
  slip: number;
  /** The flash's first frame was asked and answered stale (an older picture kept up). */
  firstStale: boolean;
}

/** Plays the timeline once from 0; `rpcMs` the server's answer time, `readMs` a file read, `decodeMs` a decode. */
async function play(o: { rpcMs: number; readMs: number; decodeMs: number; phaseMs: number }): Promise<{ slips: Slip[]; calls: number }> {
  const shows: Array<{ at: number; frame: number }> = [];
  let calls = 0;
  const wait = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
  const p = new ServerFrames({
    rpc: {
      async mediaPreviewFrames(q) {
        calls++;
        await wait(o.rpcMs);
        return { frames: q.at.map((t) => ({ at: t, key: `k-${t}`, file: `${t.replace("/", "_")}-640x360-h.webp` })) };
      },
    },
    bytes: {
      async readAll(t) {
        await wait(o.readMs);
        return new TextEncoder().encode("file" in t ? t.file : "?");
      },
    },
    decode: async (b) => {
      await wait(o.decodeMs);
      return new TextDecoder().decode(b);
    },
    projectId: "p",
    branch: "main",
    timeline: "t",
    fps: "30",
    end: TL.end,
    surface: { width: 640, height: 360, show: (img) => void shows.push({ at: Date.now(), frame: frameOfFile(img as string) }) },
  });
  let seq = 0;
  const req = (frame: number, playing: boolean) => ({ seq: ++seq, tick: seq, time: frameTime(frame, "30"), frame, planJson: "{}", dragging: false, playing, state: 1 });
  // The seek to 0, then playback: per rAF, the scheduler's nearest frame (a fixed phase between
  // the audio clock and the refreshes); a draw only when none is in flight and the frame differs.
  const t0 = Date.now();
  const seek = p.draw(req(0, false));
  await vi.advanceTimersByTimeAsync(200);
  await seek;
  let shown = 0;
  let inFlight = false;
  const wanted = new Map<number, number>(); // flash event → the first rAF that asked its first frame
  const asked: Array<{ raf: number; frame: number; stale?: boolean; got?: number | null }> = [];
  const last = Math.round(12 * 30) - 1;
  const start = Date.now() - t0;
  for (let n = 1; ; n++) {
    await vi.advanceTimersByTimeAsync(Math.round(start + n * REFRESH) - (Date.now() - t0));
    const frame = Math.min(last, Math.round(((n * REFRESH + o.phaseMs) * 30) / 1000));
    TL.events.forEach((e, k) => {
      if (!wanted.has(k) && frame >= e.frame && frame < e.frame + TL.flashFrames) wanted.set(k, n);
    });
    if (frame >= last && shown === last) break;
    if (n > 12 * 60 + 120) break;
    if (frame === shown || inFlight) continue;
    inFlight = true;
    const a: (typeof asked)[number] = { raf: n, frame };
    asked.push(a);
    void p.draw(req(frame, true)).then((d) => {
      a.stale = d.stale;
      a.got = d.frame;
      if (d.frame !== null) shown = d.frame;
      inFlight = false;
    });
  }
  p.close();
  // A picture shown during refresh interval n reaches the glass at refresh n + 1; one asked at rAF
  // n and shown before rAF n + 1 is on time.
  const slips = TL.events.map((e, k) => {
    const due = wanted.get(k)! + 1;
    const lit = shows.find((s) => isFlashFrame(TL, s.frame) && Math.floor(s.frame / 30) === Math.floor(e.frame / 30));
    const reached = lit === undefined ? Number.NaN : Math.ceil((lit.at - t0 - start) / REFRESH);
    const first = asked.find((a) => a.frame === e.frame);
    return { event: k, slip: reached - due, firstStale: first?.stale === true };
  });
  return { slips, calls };
}

describe("server frames on the flash/beep timeline (spec 6 §30.7)", () => {
  beforeEach(() => void vi.useFakeTimers({ now: 0 }));
  afterEach(() => void vi.useRealTimers());

  it("two_consecutive_flashes_slip_at_fixed_places_with_their_first_frame_stale", { timeout: 120_000 }, async () => {
    // A server answering in 5–30 ms (a loopback harness server), either phase of the audio clock
    // against the refreshes: the same two flashes, events 6 and 7, reach the surface late, each
    // with its first frame answered stale. The provider asks 8 times 4 frames apart (`AHEAD_TIMES`,
    // `ceil(30 / 8)`) and shows the latest held frame for one it does not hold; a flash frame
    // outside the batch is late by the time the next batch takes to land.
    for (const rpcMs of [5, 10, 20, 30]) {
      for (const phaseMs of [4, 12]) {
        const r = await play({ rpcMs, readMs: 1, decodeMs: 2, phaseMs });
        const slipped = r.slips.filter((x) => x.slip > 0);
        expect(slipped.map((x) => x.event), `rpc ${rpcMs} ms, phase ${phaseMs} ms`).toEqual([6, 7]);
        expect(slipped.every((x) => x.firstStale && x.slip <= 2)).toBe(true);
        expect(r.slips.filter((x) => x.slip <= 0).every((x) => !x.firstStale && x.slip === 0)).toBe(true);
      }
    }
  });

  it("where_playback_starts_moves_the_pair", { timeout: 120_000 }, async () => {
    // The phase of the frames against the refreshes (in the player: when the audio starts) moves
    // where the batches fall, so the pair moves: the glass run saw events 3–4 or 6–7.
    const pairs: number[][] = [];
    for (const phaseMs of [0, 40, 100]) {
      const r = await play({ rpcMs: 10, readMs: 1, decodeMs: 2, phaseMs });
      pairs.push(r.slips.filter((x) => x.slip > 0).map((x) => x.event));
    }
    expect(pairs).toEqual([
      [6, 7],
      [5, 6],
      [4, 5],
    ]);
  });

  it("a_slower_server_moves_which_flashes_slip", { timeout: 120_000 }, async () => {
    // 40 ms: events 4 and 7, by 2 and 3 refreshes. The places follow where the batches fall.
    const r = await play({ rpcMs: 40, readMs: 1, decodeMs: 2, phaseMs: 4 });
    expect(r.slips.filter((x) => x.slip > 0).map((x) => [x.event, x.slip, x.firstStale])).toEqual([
      [4, 2, true],
      [7, 3, true],
    ]);
  });
});
