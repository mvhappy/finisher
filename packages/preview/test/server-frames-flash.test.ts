// The macOS glass run's slip (6F Task 24, #810; spec 6 §30.7), checked without a display: the
// server-frames provider drives the flash/beep timeline (30 fps, flashes two frames long at
// 0.5 s + k s) at a 60 Hz rAF the way the player does (one draw in flight; a new one when the
// scheduler's frame differs from the one shown), against a server that answers after a fixed
// latency. It reports, per flash, how many refreshes after its due refresh its picture reached the
// surface, and whether the frame drawn then was a stale stand-in. The provider once asked every
// 4th frame ahead and showed a stand-in for the rest: two consecutive flashes per run slipped.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { frameTime, ServerFrames, WAIT_MS } from "../src/fallback/server-frames.ts";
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
async function play(o: { rpcMs: number; readMs: number; decodeMs: number; phaseMs: number }): Promise<{ slips: Slip[]; calls: number; drawMs: number[]; shown: number[]; fresh: number }> {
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
  let seeked = false;
  const seek = p.draw(req(0, false)).then(() => void (seeked = true));
  while (!seeked) await vi.advanceTimersByTimeAsync(10);
  await seek;
  let shown = 0;
  let inFlight = false;
  const wanted = new Map<number, number>(); // flash event → the first rAF that asked its first frame
  const asked: Array<{ raf: number; frame: number; stale?: boolean; got?: number | null }> = [];
  const drawMs: number[] = [];
  const shownSeq: number[] = [];
  const freshFrames = new Set<number>();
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
    const askedAt = Date.now();
    void p.draw(req(frame, true)).then((d) => {
      drawMs.push(Date.now() - askedAt);
      if (d.frame !== null) shownSeq.push(d.frame);
      if (d.frame !== null && !d.stale) freshFrames.add(d.frame);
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
  return { slips, calls, drawMs, shown: shownSeq, fresh: freshFrames.size };
}

describe("server frames on the flash/beep timeline (spec 6 §30.7)", () => {
  beforeEach(() => void vi.useFakeTimers({ now: 0 }));
  afterEach(() => void vi.useRealTimers());

  it("no_flash_slips_and_none_is_answered_stale_while_the_server_keeps_up", { timeout: 300_000 }, async () => {
    // Any answer time up to 49 ms (a batch of 8 frames is 267 ms of playback), any phase of the
    // frames against the refreshes: every flash reaches the surface on its refresh, its first frame
    // drawn from what the provider holds.
    for (let rpcMs = 1; rpcMs <= 49; rpcMs += 4) {
      for (const phaseMs of [0, 4, 12, 40, 100]) {
        const r = await play({ rpcMs, readMs: 1, decodeMs: 2, phaseMs });
        const bad = r.slips.filter((x) => x.slip !== 0 || x.firstStale);
        expect(bad, `rpc ${rpcMs} ms, phase ${phaseMs} ms`).toEqual([]);
        // One call per batch: the seek and 45 batches of 8 for 360 frames.
        expect(r.calls, `rpc ${rpcMs} ms, phase ${phaseMs} ms`).toBeLessThanOrEqual(46);
      }
    }
  });

  it("a_server_slower_than_a_batch_skips_frames_and_never_holds_the_player", { timeout: 300_000 }, async () => {
    // The bound: a server answering in more than a batch's playback (8 frames, 267 ms at 30 fps)
    // cannot keep every frame. Then frames are skipped, not waited for, and the batches are aimed
    // past where the playhead will be when they land, so the frames they bring are drawn fresh.
    // With one call of 8 frames in flight, at most 8 fresh frames per answer time: this asks for
    // at least half of that over the run (the lavapipe host's renders take about a second).
    for (const rpcMs of [400, 1000]) {
      const r = await play({ rpcMs, readMs: 1, decodeMs: 2, phaseMs: 4 });
      const at = `rpc ${rpcMs} ms`;
      // Past the first playing draw (only the seek's frame 0 is held, so it waits for its batch),
      // no draw takes longer than the bounded wait plus its picture's read and decode.
      expect(Math.max(...r.drawMs.slice(1)), at).toBeLessThanOrEqual(WAIT_MS + 1 + 2 + 1);
      expect(r.shown.every((f, i) => i === 0 || f >= r.shown[i - 1]!), at).toBe(true);
      expect(r.shown.at(-1), at).toBe(12 * 30 - 1);
      expect(r.fresh, at).toBeGreaterThanOrEqual(Math.floor((0.5 * 8 * (12_000 - rpcMs)) / rpcMs));
      // No more calls than one in flight back to back allows.
      expect(r.calls, at).toBeLessThanOrEqual(Math.ceil(12_000 / rpcMs) + 3);
    }
  });
});
