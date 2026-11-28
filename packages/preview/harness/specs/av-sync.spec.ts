// 6F Task 22: the in-page A/V offset (arch §12.7: "±1 frame at 30 fps in preview" is the CI
// budget; spec §14). On the page's own clocks, not the glass: the audio side is each beep of the
// generated flash/beep timeline found in the mixer's real output stream (a tap after the worklet:
// its first sample's context frame, mapped to performance time through `AudioClock`, the averaged
// `getOutputTimestamp` line the player uses, fed a pair every 5 ms from the tap on, so it is when
// that sample is heard); the video side
// is each frame the player draws fresh while
// playing, at its screen time: the scheduler's `displayAtMs` for the rAF that asked it (the frame
// event's `due`) when it was drawn by then, else (late) the time the draw landed plus the
// scheduler's rAF-to-glass delay, an estimate recorded but not gated. The offset of a
// frame is when its own time was heard minus when it was shown (arch §27.2's sign: sound − light,
// positive: the audio is late).
// Glass and speaker capture (§14's compensated ≤ 16 ms) is the hosts' procedure:
// `../av-capture/README.md`.
import type {} from "../harness.ts";
import { type FlashBeepProject, flashBeepProject, quantile, record, round, type Row } from "../budgets.ts";
import { isFlashFrame, rationalSeconds } from "../flash-beep.ts";
import { expect, type RunningHarness, test } from "../fixtures.ts";

const PLAY_SECONDS = 10;

const projects = new Map<string, Promise<FlashBeepProject>>();
function project(h: RunningHarness): Promise<FlashBeepProject> {
  let p = projects.get(h.origin);
  if (p === undefined) projects.set(h.origin, (p = flashBeepProject(h)));
  return p;
}

test.describe("A/V sync", () => {
  test("av_offset_in_page_within_one_frame", async ({ opened, harness }, info) => {
    test.setTimeout(600_000);
    const p = await project(harness);
    const page = opened.page;
    await page.exposeFunction("__finTicket", () => harness.ticket());
    await page.evaluate((o) => window.__harness.budgets.mount(o), { ws: `${harness.origin.replace(/^http/, "ws")}/rpc`, projectId: p.projectId, timeline: p.timeline, width: 320, height: 180 });
    const r = await page.evaluate((s) => window.__harness.budgets.play(s), PLAY_SECONDS);
    await page.evaluate(() => window.__harness.budgets.close());
    expect(r.tapped, "the mixer's output was tapped").toBe(true);
    expect(r.frames.filter((f) => f.stale !== true && f.late !== true).every((f) => typeof f.due === "number" || f.at < r.startedAt)).toBe(true);

    // The audio side: playback from 0 hears every beep in order, so onset k is event k. Each
    // gives `heard − time` (ms); one clock maps them all, so they agree to well under a ms.
    const events = p.tl.events.filter((e) => e.seconds < r.played);
    const heard = r.beeps.map((b, k) => b.perfMs - p.tl.events[k]!.seconds * 1000);
    const audioZero = quantile(heard, 0.5);
    const audioSpread = Math.max(...heard) - Math.min(...heard);
    // The video side: fresh frames drawn while playing (a stale draw keeps an older frame up:
    // a drop, counted by the budgets rows, not an offset). An on-time frame is timed at its due
    // screen time, so this row checks the scheduler's choice of frame against the audio clock and
    // the beep mapping; it does not measure paint latency (the glass row, measured on hosts, does).
    const fps = rationalSeconds(p.tl.fps); // frames per second, also for a rate such as 30000/1001
    const oneFrameMs = 1000 / fps;
    const delay = r.report.scheduler?.displayDelayMs ?? 0;
    const fresh = r.frames.filter((f) => f.stale !== true && f.at >= r.startedAt && f.at <= r.stoppedAt);
    // A frame the provider drew after its due time (`late`, the player's `frames.late`: server
    // frames waiting on a fetch or a decode) is shown late; it is left out of the gated row and
    // counted with the drops, its offset estimated from when the draw landed and recorded.
    const screenAt = (f: (typeof fresh)[number]): number => (f.late !== true && f.due !== undefined ? f.due : f.at + delay);
    const offsets = fresh.map((f) => audioZero + (f.frame * 1000) / fps - screenAt(f));
    const onTime = offsets.filter((_, i) => fresh[i]!.late !== true);
    const lateFraction = (fresh.length - onTime.length) / Math.max(1, fresh.length);
    const abs = onTime.map(Math.abs);
    const allAbs = offsets.map(Math.abs);
    // The flash frames among them (the ones a glass capture would time), recorded.
    const flash = fresh.flatMap((f, i) => (isFlashFrame(p.tl, f.frame) ? [{ frame: f.frame, offsetMs: round(offsets[i]!) }] : []));
    const histogram: Record<string, number> = {};
    for (const o of offsets) {
      const bin = `${Math.floor(o / 5) * 5}`;
      histogram[bin] = (histogram[bin] ?? 0) + 1;
    }
    const rows: Row[] = [
      // arch §12.7's CI budget: ±1 frame at 30 fps, on the in-page clocks (p95 of |offset|).
      { name: "avOffsetAbsP95Ms", unit: "ms", value: round(quantile(abs, 0.95)), ci: round(oneFrameMs) },
      { name: "avOffsetP50Ms", unit: "ms", value: round(quantile(onTime, 0.5)) },
      { name: "avOffsetMaxAbsMs", unit: "ms", value: round(Math.max(...abs)) },
      { name: "framesMeasured", unit: "frames", value: onTime.length },
      // With the late frames in: what a viewer of server frames sees (recorded, not gated).
      { name: "avOffsetAbsP95MsAllFrames", unit: "ms", value: round(quantile(allAbs, 0.95)) },
      { name: "framesLate", unit: "frames", value: fresh.length - onTime.length },
      // The gated row must not rest on a few frames: at most 80 % of the fresh frames late (the
      // three shells measured 20–23 % on a loaded host with server frames).
      { name: "framesLateFraction", unit: "", value: round(lateFraction, 3), ci: 0.8 },
      { name: "beepsHeard", unit: "beeps", value: r.beeps.length },
      { name: "audioClockSpreadMs", unit: "ms", value: round(audioSpread, 3), ci: 5 },
      // §14's compensated |offset| p95 ≤ 16 ms is a glass measurement: hosts, av-capture/README.md.
      { name: "avOffsetGlassP95Ms", unit: "ms", value: null, strict: 16, note: "glass capture: hosts only (av-capture/README.md)" },
    ];
    const v = record(info, "av-sync", rows, { provider: r.report.provider, audioPath: r.report.audioPath, displayDelayMs: delay, histogramMs: histogram, flashFrames: flash, beepsPerfMs: r.beeps.map((b) => round(b.perfMs)), expectedBeeps: events.length });
    // Every beep the run played was heard, at its exact place on one clock.
    expect(r.beeps.length).toBeGreaterThanOrEqual(events.length - 1);
    expect(r.beeps.length).toBeGreaterThanOrEqual(5);
    expect(onTime.length).toBeGreaterThanOrEqual(10);
    expect(v.failures).toEqual([]);
  });
});
