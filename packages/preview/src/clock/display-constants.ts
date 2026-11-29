/**
 * `DisplayConstants` (6F Decision 15, arch §27.2 S3b): the per-platform terms that turn an
 * Element Timing `presentationTime` into the moment light leaves the panel.
 *
 * - `offsetMs` is `presentationTime − real display time`, measured per (OS, browser): §27.2 found
 *   `presentationTime` 1.75 ms *after* the real display time on macOS and 4.8 ms *before* it on
 *   Windows; the macOS row is re-measured since (6F Task 24, below). "The display-correction constant is per platform and measured, never assumed", so
 *   every other platform is 0 with `measured: false` (and a notice) until Batch H measures it.
 * - `scanOutFraction` × the display refresh interval is scan-out: the time from the start of a
 *   refresh to the middle of the panel being drawn. §27.2 names the term without a number; this
 *   module takes half a refresh (a mid-screen picture) and records it here so Batch H can replace it.
 * - `panelResponseMs` is 5 ms "until physically verified" (§27.2), hence `panelVerified: false`.
 */

export type DisplayOs = "macos" | "windows" | "linux" | "other";
export type DisplayBrowser = "chromium" | "electron" | "other";

export interface DisplayPlatform {
  os: DisplayOs;
  browser: DisplayBrowser;
}

export interface DisplayConstant extends DisplayPlatform {
  /** `presentationTime − real display time`, ms; subtracted from the presentation estimate. */
  offsetMs: number;
  /** Whether `offsetMs` was measured on this platform (arch §27.2) or is the unmeasured 0. */
  measured: boolean;
  /** Scan-out as a fraction of the display refresh interval. */
  scanOutFraction: number;
  /** Panel response, ms (5 ms until verified, arch §27.2). */
  panelResponseMs: number;
  panelVerified: boolean;
}

/** Panel response until a physical check (arch §27.2: "5 ms until physically verified"). */
export const PANEL_RESPONSE_MS = 5;
/** Scan-out to mid-panel: half a refresh. */
export const SCAN_OUT_FRACTION = 0.5;

const measured = (os: DisplayOs, browser: DisplayBrowser, offsetMs: number): DisplayConstant => ({
  os,
  browser,
  offsetMs,
  measured: true,
  scanOutFraction: SCAN_OUT_FRACTION,
  panelResponseMs: PANEL_RESPONSE_MS,
  panelVerified: false,
});

/**
 * The measured rows. Electron is Chromium's renderer and compositor, so it shares Chromium's row
 * (on macOS measured in both Electron shells too, −0.528 to −0.538 ms, 2026-11-29, spec 6 §30.7).
 *
 * - macOS −0.54 ms: 6F Task 24's glass capture, 2026-11-29 (spec 6 §30.7; harness
 *   `specs/glass.spec.ts`), Chromium on an Apple M4's built-in 60 Hz display, ScreenCaptureKit's
 *   composite: the median of the fit half of 523 Element Timing markers against their own glass
 *   onsets, 506 of them on the same refresh. Six runs agree (−0.528 to −0.554 ms, three shells);
 *   arch §27.2's spike had +1.75 ms.
 * - Windows −4.8 ms: arch §27.2 S3b, not re-measured yet.
 */
export const DISPLAY_CONSTANTS: readonly DisplayConstant[] = [
  measured("macos", "chromium", -0.54),
  measured("macos", "electron", -0.54),
  measured("windows", "chromium", -4.8),
  measured("windows", "electron", -4.8),
];

/** The row for a platform; an unlisted one is 0 with `measured: false` (never assumed, §27.2). */
export function displayConstantsFor(p: DisplayPlatform): DisplayConstant {
  const row = DISPLAY_CONSTANTS.find((c) => c.os === p.os && c.browser === p.browser);
  return row ?? { ...measured(p.os, p.browser, 0), measured: false };
}

/** The notice an unmeasured row puts in the player's report (Decision 15). */
export interface DisplayUnmeasuredNotice {
  kind: "displayUnmeasured";
  os: DisplayOs;
  browser: DisplayBrowser;
  message: string;
}

export function displayNotice(c: DisplayConstant): DisplayUnmeasuredNotice | null {
  if (c.measured) return null;
  return {
    kind: "displayUnmeasured",
    os: c.os,
    browser: c.browser,
    message: `the display correction for ${c.os}/${c.browser} is not measured; A/V sync uses 0 ms`,
  };
}

/** Reads the platform from a `navigator`-like object (injected, so it is testable). */
export function detectDisplayPlatform(nav: { userAgent: string }): DisplayPlatform {
  const ua = nav.userAgent;
  const os: DisplayOs = /Mac OS X|Macintosh/.test(ua)
    ? "macos"
    : /Windows NT/.test(ua)
      ? "windows"
      : /Linux|X11|CrOS/.test(ua)
        ? "linux"
        : "other";
  const browser: DisplayBrowser = /Electron\//.test(ua) ? "electron" : /Chrome\/|Chromium\//.test(ua) ? "chromium" : "other";
  return { os, browser };
}
