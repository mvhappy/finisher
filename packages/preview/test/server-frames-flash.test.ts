// The macOS glass run's slip (6F Task 24, #810; spec 6 §30.7), checked without a display: the
// server-frames provider drives the flash/beep timeline (flashes two frames long at 0.5 s + k s)
// at a 60 Hz rAF the way the player does (one draw in flight; a new one when the scheduler's frame
// differs from the one shown), against a server that answers after a fixed latency. It reports,
// per flash, how many refreshes after its due refresh its picture reached the surface, and whether
// the frame drawn then was a stale stand-in. The provider once asked every 4th frame ahead and
// showed a stand-in for the rest: two consecutive flashes per run slipped.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { frameTime, ServerFrames, WAIT_MS } from "../src/fallback/server-frames.ts";
import { flashBeep, isFlashFrame } from "../harness/flash-beep.ts";

const REFRESH = 1000 / 60;
const SECONDS = 12;

interface Slip {
  event: number;
  /** Refreshes between the refresh the flash was due on and the one it reached. */
  slip: number;
  /** The flash's first frame was asked and answered stale (an older picture kept up). */
  firstStale: boolean;
}

interface PlayOptions {
  /** The server's answer time, a file read and a decode, ms. */
  rpcMs: number;
  readMs: number;
  decodeMs: number;
  /** The frames' phase against the refreshes, ms. */
  phaseMs: number;
  /** The timeline's frame rate (default 30). */
  fps?: number;
  /** An edit while playing: from this time on (ms after playback starts) the draws are of state 2. */
  editAtMs?: number;
  /** A seek while playing: at this time the playhead jumps `seekBy` frames (a paused draw there first). */
  seekAtMs?: number;
  seekBy?: number;
}

interface Played {
  slips: Slip[];
  calls: number;
  /** Every playing draw's time to answer, ms, and when it was asked (ms after playback starts). */
  draws: Array<{ ms: number; at: number; stale: boolean; state: number }>;
  shown: number[];
  fresh: number;
  last: number;
}

/** Plays the timeline once from 0. */
async function play(o: PlayOptions): Promise<Played> {
  const fps = o.fps ?? 30;
  const rate = String(fps);
  const tl = flashBeep({ fps: rate, end: String(SECONDS) });
  const frameOfFile = (file: string): number => {
    const [n, d = "1"] = file.split("-")[0]!.split("_");
    return Math.round((Number(n) / Number(d)) * fps);
  };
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
    fps: rate,
    end: tl.end,
    surface: { width: 640, height: 360, show: (img) => void shows.push({ at: Date.now(), frame: frameOfFile(img as string) }) },
  });
  let seq = 0;
  const req = (frame: number, playing: boolean, state: number) => ({ seq: ++seq, tick: seq, time: frameTime(frame, rate), frame, planJson: `{"s":${state}}`, dragging: false, playing, state });
  const settle = async <T,>(d: Promise<T>): Promise<T> => {
    let done = false;
    void d.then(() => void (done = true));
    while (!done) await vi.advanceTimersByTimeAsync(1);
    return d;
  };
  // The seek to 0, then playback: per rAF, the scheduler's nearest frame (a fixed phase between
  // the audio clock and the refreshes); a draw only when none is in flight and the frame differs.
  await settle(p.draw(req(0, false, 1)));
  const t0 = Date.now();
  let shown = 0;
  let inFlight = false;
  let offset = 0;
  let seeked = false;
  const wanted = new Map<number, number>(); // flash event → the first rAF that asked its first frame
  const asked: Array<{ raf: number; frame: number; stale?: boolean }> = [];
  const draws: Played["draws"] = [];
  const shownSeq: number[] = [];
  const freshFrames = new Set<number>();
  const last = SECONDS * fps - 1;
  for (let n = 1; ; n++) {
    await vi.advanceTimersByTimeAsync(Math.max(0, Math.round(n * REFRESH) - (Date.now() - t0)));
    const now = Date.now() - t0;
    if (!seeked && o.seekAtMs !== undefined && now >= o.seekAtMs && !inFlight) {
      seeked = true;
      offset += o.seekBy ?? 0;
      const to = Math.min(last, Math.round(((n * REFRESH + o.phaseMs) * fps) / 1000) + offset);
      const d = await settle(p.draw(req(to, false, 1)));
      if (d.frame !== null) shown = d.frame;
      continue;
    }
    const frame = Math.min(last, Math.round(((n * REFRESH + o.phaseMs) * fps) / 1000) + offset);
    tl.events.forEach((e, k) => {
      if (!wanted.has(k) && frame >= e.frame && frame < e.frame + tl.flashFrames) wanted.set(k, n);
    });
    if (frame >= last && shown === last) break;
    if (n > SECONDS * 60 + 120) break;
    if (frame === shown || inFlight) continue;
    inFlight = true;
    const state = o.editAtMs !== undefined && now >= o.editAtMs ? 2 : 1;
    const a: (typeof asked)[number] = { raf: n, frame };
    asked.push(a);
    const askedAt = Date.now();
    void p.draw(req(frame, true, state)).then((d) => {
      draws.push({ ms: Date.now() - askedAt, at: askedAt - t0, stale: d.stale, state });
      if (d.frame !== null) shownSeq.push(d.frame);
      if (d.frame !== null && !d.stale) freshFrames.add(d.frame);
      a.stale = d.stale;
      if (d.frame !== null) shown = d.frame;
      inFlight = false;
    });
  }
  p.close();
  // A picture shown during refresh interval n reaches the glass at refresh n + 1; one asked at rAF
  // n and shown before rAF n + 1 is on time.
  const slips = tl.events.map((e, k) => {
    const due = wanted.get(k)! + 1;
    const lit = shows.find((s) => isFlashFrame(tl, s.frame) && Math.floor(s.frame / fps) === Math.floor(e.frame / fps));
    const reached = lit === undefined ? Number.NaN : Math.ceil((lit.at - t0) / REFRESH);
    const first = asked.find((x) => x.frame === e.frame);
    return { event: k, slip: reached - due, firstStale: first?.stale === true };
  });
  return { slips, calls, draws, shown: shownSeq, fresh: freshFrames.size, last };
}

describe("server frames on the flash/beep timeline (spec 6 §30.7)", () => {
  beforeEach(() => void vi.useFakeTimers({ now: 0 }));
  afterEach(() => void vi.useRealTimers());

  it("no_flash_slips_and_none_is_answered_stale_while_the_server_keeps_up", { timeout: 600_000 }, async () => {
    // Any answer time up to 49 ms (a batch of 8 frames is 133–333 ms of playback at 60–24 fps),
    // any phase of the frames against the refreshes: every flash reaches the surface on its
    // refresh, its first frame drawn from what the provider holds. At 60 fps a server answering in
    // 17 ms or more already has a lead (a frame is 16.7 ms).
    for (const fps of [30, 60, 24]) {
      for (let rpcMs = 1; rpcMs <= 49; rpcMs += 4) {
        for (const phaseMs of [0, 4, 12, 40, 100]) {
          const r = await play({ rpcMs, readMs: 1, decodeMs: 2, phaseMs, fps });
          const at = `${fps} fps, rpc ${rpcMs} ms, phase ${phaseMs} ms`;
          expect(r.slips.filter((x) => x.slip !== 0 || x.firstStale), at).toEqual([]);
          // One call per batch: the seek and a batch of 8 per 8 frames.
          expect(r.calls, at).toBeLessThanOrEqual(1 + Math.ceil((SECONDS * fps) / 8));
        }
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
      expect(Math.max(...r.draws.slice(1).map((d) => d.ms)), at).toBeLessThanOrEqual(WAIT_MS + 1 + 2 + 1);
      expect(r.shown.every((f, i) => i === 0 || f >= r.shown[i - 1]!), at).toBe(true);
      expect(r.shown.at(-1), at).toBe(r.last);
      expect(r.fresh, at).toBeGreaterThanOrEqual(Math.floor((0.5 * 8 * (SECONDS * 1000 - rpcMs)) / rpcMs));
      // No more calls than one in flight back to back allows.
      expect(r.calls, at).toBeLessThanOrEqual(Math.ceil((SECONDS * 1000) / rpcMs) + 3);
    }
  });

  it("an_edit_while_playing_with_a_lead_holds_the_picture_briefly_and_a_seek_not_at_all", { timeout: 300_000 }, async () => {
    // A slow server (400 ms, a lead of 13 frames at 30 fps). An edit at 5 s: nothing of the new
    // state is held to stand in, so a draw waits for its own frame: at most the call in flight and
    // its own. A seek at 5 s (3 s ahead, same state): the seek's frame stands in at once.
    const rpcMs = 400;
    const edit = await play({ rpcMs, readMs: 1, decodeMs: 2, phaseMs: 4, editAtMs: 5_000 });
    const held = edit.draws.filter((d) => d.state === 2);
    expect(held.length).toBeGreaterThan(0);
    expect(Math.max(...held.map((d) => d.ms))).toBeLessThanOrEqual(1.6 * rpcMs);
    // Then playback carries on in the new state, with fresh frames of it.
    expect(held.filter((d) => !d.stale).length).toBeGreaterThan(20);
    const seek = await play({ rpcMs, readMs: 1, decodeMs: 2, phaseMs: 4, seekAtMs: 5_000, seekBy: 90 });
    const after = seek.draws.filter((d) => d.at > 5_000);
    expect(after.length).toBeGreaterThan(0);
    expect(Math.max(...after.map((d) => d.ms))).toBeLessThanOrEqual(WAIT_MS + 1 + 2 + 1);
    expect(seek.shown.at(-1)).toBe(seek.last);
  });
});
