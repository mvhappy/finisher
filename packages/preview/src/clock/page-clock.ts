/**
 * The page's clock for the player (6F Decision 15): rAF, `performance.now`, the display row of
 * this platform and the Element Timing probe, whose entries go to the scheduler's sink. The
 * globals are injected so the wiring is tested without a browser.
 */
import type { CoreOptions, ProbeSink } from "../player.ts";
import { detectDisplayPlatform, displayConstantsFor } from "./display-constants.ts";
import { attachElementTimingProbe } from "./presentation-probe.ts";

/** The page globals `pageClock` reads (injected in tests). */
export interface PageScope {
  readonly document: unknown;
  readonly PerformanceObserver?: unknown;
  readonly requestAnimationFrame: (f: (ts: number) => void) => number;
  readonly cancelAnimationFrame: (id: number) => void;
  readonly performance: { now(): number };
  readonly navigator: { userAgent: string };
}

/** rAF, the clock, the display row and the Element Timing probe of a page. */
export function pageClock(g: PageScope = globalThis as unknown as PageScope): Pick<CoreOptions, "raf" | "cancelRaf" | "now" | "display" | "displayIntervalMs" | "probe"> {
  const Observer = g.PerformanceObserver;
  return {
    raf: (f) => g.requestAnimationFrame(f),
    cancelRaf: (id) => g.cancelAnimationFrame(id),
    now: () => g.performance.now(),
    display: displayConstantsFor(detectDisplayPlatform(g.navigator)),
    displayIntervalMs: 1000 / 60,
    ...(typeof Observer !== "function"
      ? {}
      : { probe: (sink: ProbeSink) => attachElementTimingProbe({ document: g.document as never, PerformanceObserver: Observer as never, onPresented: (id, t) => sink.presented(id, t), onUnusable: (id) => sink.unusable(id) }) }),
  };
}
