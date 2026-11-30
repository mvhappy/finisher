// 6F Task 24 (#810): A/V latency on the glass, macOS, with ScreenCaptureKit (`../av-capture/README.md`):
// spec §14's preview row, compensated |offset| p95 ≤ 16 ms of light and sound leaving the machine,
// and the macOS display constant (`src/clock/display-constants.ts`) re-measured. The real player
// plays the flash/beep timeline in a visible window while the capture tool records that window's
// frames and its audio on the host clock; a DOM marker with `elementtiming` flashes beside the
// canvas, so Element Timing's `presentationTime` (mapped to the host clock through Node's
// `hrtime`, which is `mach_absolute_time` too) can be set against the marker's own glass time.
// It needs a person's session: unlocked, the display awake, the window uncovered, sound on.
// Skipped unless `FIN_GLASS=1` on macOS; `pnpm --filter @finisher/preview glass` runs it.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { checkoutTarget } from "../../../../scripts/fetch-electron-ffmpeg.mjs";
import type {} from "../harness.ts";
import { flashBeepProject, record } from "../budgets.ts";
import { isFlashFrame, rationalSeconds } from "../flash-beep.ts";
import { clockMapping } from "../glass.ts";
import { analyseRunDir, buildTool, check, type Check, checkClock, framesSkipped, type PageRecord, runFolder, startCapture } from "../glass-run.ts";
import { expect, test } from "../fixtures.ts";

const GLASS = process.env.FIN_GLASS === "1";
const RUNS = Number(process.env.FIN_GLASS_RUNS ?? "20");
/** The flash/beep timeline's frame rate: 60 shows whether a playing draw ever costs the next rAF its frame. */
const FPS = process.env.FIN_GLASS_FPS ?? "30";
const AUDIO = process.env.FIN_GLASS_AUDIO ?? "display";
/** Short plays, each after a pause, before the measured runs (#810's stress: a check after many resumes). */
const RESUMES = Number(process.env.FIN_GLASS_RESUMES ?? "0");
/** Each pause suspends the context, so each play resumes it (the long-pause path; the pre-#810 behaviour). */
const SUSPEND = process.env.FIN_GLASS_SUSPEND === "1";
/** The pause between measured runs, ms: past `SUSPEND_AFTER_MS` (25 s) the context is suspended and resumed between runs. */
const PAUSE_MS = Number(process.env.FIN_GLASS_PAUSE_MS ?? "1000");
/** Whole runs played and not measured before the capture: a long-pause run's first run is the cold start. */
const WARMUP = Number(process.env.FIN_GLASS_WARMUP ?? "0");
const VIDEO = process.env.FIN_GLASS_VIDEO ?? "display";
/** The player's canvas (CSS px, at the page's top-left) and the marker beside it. */
const W = 640;
const H = 360;
const MARK = { left: W + 40, top: 0, size: 240 };

test.use({ visible: true });

test.describe("A/V on the glass", () => {
  test.skip(!GLASS || process.platform !== "darwin", "the glass capture runs on a macOS host with FIN_GLASS=1 (av-capture/README.md)");

  test("av_offset_on_the_glass", async ({ opened, harness }, info) => {
    test.setTimeout((RUNS + WARMUP) * (20_000 + PAUSE_MS) + RESUMES * 3_000 + 300_000);
    const target = checkoutTarget();
    const tool = process.env.FIN_GLASS_TOOL ?? buildTool(join(target, "glass"));
    const pre = check(tool);
    if (!pre.ok) throw new Error(`the glass capture cannot run: ${pre.problem}`);
    // The page's clock is mapped to the capture's through Node's `hrtime`: both must be `mach_absolute_time`.
    const clock = checkClock(tool);
    if (!clock.ok) throw new Error(`Node's hrtime is not the capture tool's host clock (${clock.outsideMs} ms apart)`);
    const out = runFolder({ parent: process.env.FIN_GLASS_OUT, target, shell: info.project.name, at: new Date() });
    mkdirSync(out, { recursive: true });
    console.log(`glass run: raw data in ${out}`);

    const p = await flashBeepProject(harness, { fps: FPS });
    const page = opened.page;
    const title = `fin-glass-${process.pid}-${Date.now()}`;
    await page.exposeFunction("__finTicket", () => harness.ticket());
    await page.evaluate((t) => {
      document.title = t;
      document.documentElement.style.background = "#000";
      Object.assign(document.body.style, { background: "#000", margin: "0" });
    }, title);
    await page.evaluate((o) => window.__harness.budgets.mount(o), { ws: `${harness.origin.replace(/^http/, "ws")}/rpc`, projectId: p.projectId, timeline: p.timeline, width: W, height: H });
    await page.bringToFront();

    // The window, once the window server lists it uncovered (a minute, saying what covers it).
    let found: Check | undefined;
    let said: string | undefined;
    for (const until = Date.now() + 60_000; Date.now() < until; await page.waitForTimeout(500)) {
      found = check(tool, title);
      if (found.ok) break;
      if (found.problem !== said) console.log(`glass: waiting for the player window: ${(said = found.problem)}`);
      await page.bringToFront();
    }
    if (found?.ok !== true || found.window === undefined) throw new Error(`the glass capture cannot run: ${found?.problem ?? "no check"}`);
    // Regions in points from the window's top-left: the page's content is the window's bottom
    // `innerHeight` (the title bar and toolbar above it; the page has no emulated viewport in a
    // visible window, `fixtures.ts`); the middle half of each, so a point or two of misplacement
    // never reaches an edge.
    const inner = await page.evaluate(() => ({ w: innerWidth, h: innerHeight, dpr: devicePixelRatio }));
    if (inner.w < MARK.left + MARK.size || inner.h < H) throw new Error(`the page is ${inner.w} × ${inner.h}: the canvas and the marker need ${MARK.left + MARK.size} × ${H}`);
    const top = found.window.frame[3] - inner.h;
    const regions = [`canvas:${W / 4},${top + H / 4},${W / 2},${H / 2}`, `marker:${MARK.left + MARK.size / 4},${top + MARK.top + MARK.size / 4},${MARK.size / 2},${MARK.size / 2}`];

    const mapping = async () => {
      const s: Array<{ beforeMs: number; perfMs: number; afterMs: number }> = [];
      for (let i = 0; i < 60; i++) {
        const beforeMs = Number(process.hrtime.bigint()) / 1e6;
        const perfMs = await page.evaluate(() => performance.now());
        s.push({ beforeMs, perfMs, afterMs: Number(process.hrtime.bigint()) / 1e6 });
      }
      return clockMapping(s);
    };
    if (RESUMES > 0) {
      const c = await page.evaluate((o) => window.__harness.budgets.cycle(o.n, { suspend: o.suspend }), { n: RESUMES, suspend: SUSPEND });
      console.log(`glass: ${c.cycles} plays after a pause before the runs (${c.suspended} with the context suspended)`);
    }
    const before = await mapping();

    const seconds = rationalSeconds(p.tl.end);
    for (let k = 0; k < WARMUP; k++) {
      await page.evaluate((s) => window.__harness.budgets.play(s), seconds);
      await page.waitForTimeout(PAUSE_MS);
    }
    if (WARMUP > 0) console.log(`glass: ${WARMUP} warm-up runs before the capture`);
    const cap = await startCapture(tool, ["--title", title, "--out", out, "--seconds", `${Math.ceil(RUNS * (seconds + 8 + PAUSE_MS / 1000) + 120)}`, "--audio", AUDIO, "--video", VIDEO, ...regions.flatMap((r) => ["--region", r])]);
    let code: number | null;
    const runs: PageRecord["runs"] = [];
    let marks: PageRecord["marks"] | undefined;
    let display: PageRecord["display"] | undefined;
    try {
      // The marker: a fresh `elementtiming` text element (Element Timing reports a first paint
      // only), white on black, every 30 rAFs for 6 rAFs, as the scheduler's probe is made.
      await page.evaluate((m) => {
        const got: Array<{ id: number; presentationTime: number; renderTime: number }> = [];
        const obs = new PerformanceObserver((list) => {
          for (const e of list.getEntries() as Array<PerformanceEntry & { identifier?: string; presentationTime?: number; renderTime?: number }>) {
            if (!e.identifier?.startsWith("fin-glass-")) continue;
            got.push({ id: Number(e.identifier.slice(10)), presentationTime: e.presentationTime ?? 0, renderTime: e.renderTime ?? 0 });
          }
        });
        obs.observe({ type: "element", buffered: false });
        let n = 0;
        let id = 0;
        let on = true;
        let live: { el: HTMLElement; at: number } | undefined;
        const loop = (): void => {
          if (!on) return;
          n++;
          if (live !== undefined && n - live.at >= 6) {
            live.el.remove();
            live = undefined;
          }
          if (live === undefined && n % 30 === 0) {
            const el = document.createElement("div");
            el.setAttribute("elementtiming", `fin-glass-${id++}`);
            Object.assign(el.style, { position: "fixed", left: `${m.left}px`, top: `${m.top}px`, width: `${m.size}px`, height: `${m.size}px`, background: "#fff", color: "#fff", fontSize: `${m.size}px`, lineHeight: `${m.size}px`, overflow: "hidden" });
            el.textContent = "M";
            document.body.append(el);
            live = { el, at: n };
          }
          requestAnimationFrame(loop);
        };
        requestAnimationFrame(loop);
        (window as unknown as { __glassStop: () => typeof got }).__glassStop = () => {
          on = false;
          live?.el.remove();
          obs.disconnect();
          return got;
        };
      }, MARK);

      let busyBefore = 0;
      for (let k = 0; k < RUNS; k++) {
        const ended = cap.ended();
        if (ended !== undefined) throw new Error(`the capture tool ended before run ${k + 1} of ${RUNS} (${ended}); raw data so far in ${out}`);
        const r = await page.evaluate((o) => window.__harness.budgets.play(o.seconds, { suspend: o.suspend }), { seconds, suspend: SUSPEND });
        const s = r.report.scheduler;
        if (s !== undefined) display = { os: s.display.os, browser: s.display.browser, offsetMs: s.display.offsetMs, measured: s.display.measured, canvasLagRefreshes: s.display.canvasLagRefreshes };
        runs.push({
          fromPerfMs: r.startedAt,
          toPerfMs: r.stoppedAt,
          played: r.played,
          displayDelayMs: s?.displayDelayMs ?? Number.NaN,
          probes: s?.probes ?? 0,
          lateFrames: s?.lateFrames ?? 0,
          inPageBeeps: r.beeps.length,
          // Each beep's heard time, so the capture's sound is set against the page's (`glassSoundVsHeardMs`).
          beeps: r.beeps.map((b) => ({ frame: b.frame, perfMs: b.perfMs })),
          frames: r.report.frames,
          // rAFs that wanted a new frame while a draw (held or drawing) was in flight, this run's
          // (`report.frames.busy` counts from the mount), and every rAF of the run.
          busy: { rafs: r.rafs.length, busy: r.report.frames.busy - busyBefore },
          // The playing frames never drawn fresh between the first and the last (drops).
          skipped: framesSkipped(r.frames.filter((f) => f.stale !== true && f.due !== undefined).map((f) => f.frame)),
          // The draws around each flash (the frame before, its frames, the frame after) and every
          // stale one (whose `frame` is the stand-in kept up): a slip on the glass is set against these.
          // The context's latencies and its timestamp line's offset this run (#810).
          audio: r.audio,
          flashDraws: r.frames.filter((f) => f.stale === true || isFlashFrame(p.tl, f.frame) || isFlashFrame(p.tl, f.frame - 1) || isFlashFrame(p.tl, f.frame + 1)).map((f) => ({ frame: f.frame, shown: f.shown ?? null, stale: f.stale === true, late: f.late === true, atMs: f.at, dueMs: f.due ?? null, rafMs: f.raf ?? null, holdUntilMs: f.holdUntil ?? null })),
        });
        busyBefore = r.report.frames.busy;
        await page.waitForTimeout(PAUSE_MS);
      }
      marks = await page.evaluate(() => (window as unknown as { __glassStop: () => PageRecord["marks"] }).__glassStop());
    } finally {
      code = await cap.stop();
      await page.evaluate(() => window.__harness.budgets.close()).catch(() => undefined);
      // The page's half of the raw data, kept whatever happened, so the folder can be analysed again.
      const after = await mapping().catch(() => before);
      const ev = p.tl.events;
      const rec: PageRecord = {
        shell: info.project.name,
        userAgent: await page.evaluate(() => navigator.userAgent).catch(() => ""),
        title,
        display: display ?? { os: "unknown", browser: "unknown", offsetMs: 0, measured: false },
        mapping: { before, after },
        runs,
        marks: marks ?? [],
        canvasRegion: "canvas",
        markerRegion: "marker",
        timeline: { firstMs: ev[0]!.seconds * 1000, periodMs: (ev[1]!.seconds - ev[0]!.seconds) * 1000, eventFrames: ev.map((e) => e.frame), fps: p.tl.fps },
      };
      writeFileSync(join(out, "page.json"), JSON.stringify(rec, null, 2));
    }
    // Analysed before the run is judged, so a failed run still leaves its result beside its data.
    let res: ReturnType<typeof analyseRunDir> | undefined;
    let failed: unknown;
    try {
      res = analyseRunDir(out);
      writeFileSync(join(out, "result.json"), JSON.stringify(res, null, 2));
    } catch (e) {
      failed = e;
    }
    expect(code, `the capture tool's exit (3: the session locked or the display slept; 4: the stream failed): ${cap.ended() ?? ""}; ${out}`).toBe(0);
    if (display === undefined) throw new Error("the player reported no scheduler (the fallback player ran: no WebGPU?)");
    if (res === undefined) throw new Error(`the analysis of ${out} failed: ${failed instanceof Error ? failed.message : String(failed)}`);
    const a = res.analysis;
    const v = record(info, "glass", res.rows, {
      out,
      refreshHz: found.refreshHz,
      window: found.window,
      page: inner,
      audio: AUDIO,
      video: VIDEO,
      resumes: RESUMES,
      suspend: SUSPEND,
      pauseMs: PAUSE_MS,
      warmup: WARMUP,
      display,
      capture: res.capture,
      uncompensated: a.uncompensated,
      compensated: a.compensated,
      displayEstimate: a.display === undefined ? undefined : { ...a.display, offsetsMs: undefined },
      displayClock: { uncompensated: res.displayClock.uncompensated, compensated: res.displayClock.compensated },
      offsetsMs: a.events.map((e) => ({ run: e.run, index: e.index, half: e.half, offsetMs: +e.offsetMs.toFixed(3) })),
      markOffsetsMs: a.display?.offsetsMs.map((x) => +x.toFixed(3)),
    });
    expect(res.capture.errors, "the capture's errors").toEqual([]);
    const perRun = p.tl.events.length;
    expect(res.capture.lightOnsets, `flashes seen in the canvas region (none: the window was covered or the region is off; ${out})`).toBeGreaterThanOrEqual(RUNS * (perRun - 2));
    expect(res.capture.soundOnsets, `beeps in the captured audio (none: the output muted or another device chosen; ${out})`).toBeGreaterThanOrEqual(RUNS * (perRun - 2));
    expect(a.compensated.held.n, "held-out events").toBeGreaterThanOrEqual(Math.floor((RUNS * (perRun - 3)) / 2));
    expect(v.failures).toEqual([]);
  });
});
