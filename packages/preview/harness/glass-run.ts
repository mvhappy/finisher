// The glass capture's Node side (6F Task 24, #810; `av-capture/README.md`): builds and drives the
// capture tool (`av-capture/GlassCapture.swift`), keeps a run's raw files in one folder, and turns
// a folder into the rows (`glass.ts` does the analysis). `specs/glass.spec.ts` plays the run; a
// kept folder is analysed again with `node packages/preview/harness/glass-run.ts <folder>`.
// macOS only. Test tooling, never shipped.
import { type ChildProcess, spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { PANEL_RESPONSE_MS, SCAN_OUT_FRACTION } from "../src/clock/display-constants.ts";
import { quantile, round, type Row } from "./budgets.ts";
import { analyseGlass, type FlashDue, type GlassAnalysis, type GlassTerms, glassTerms, lightOnsets, parseCapture, runSteps, soundOnsets, type Stats } from "./glass.ts";

const here = dirname(fileURLToPath(import.meta.url));
export const TOOL_SOURCE = join(here, "av-capture", "GlassCapture.swift");

/** Builds the capture tool into `dir` (once per source change) and returns its path. */
export function buildTool(dir: string): string {
  mkdirSync(dir, { recursive: true });
  const exe = join(dir, "fin-glass-capture");
  if (existsSync(exe) && statSync(exe).mtimeMs >= statSync(TOOL_SOURCE).mtimeMs) return exe;
  const r = spawnSync("swiftc", ["-O", "-swift-version", "5", "-o", exe, TOOL_SOURCE], { encoding: "utf8", timeout: 600_000 });
  if (r.error) throw new Error(`swiftc did not run (install the Xcode command-line tools): ${r.error.message}`);
  if (r.status !== 0) throw new Error(`swiftc failed building the glass capture tool:\n${r.stderr}`);
  return exe;
}

export interface Check {
  ok: boolean;
  problem?: string;
  screenRecording: boolean;
  locked: boolean;
  displayAsleep: boolean;
  window?: { id: number; title: string; pid: number; frame: [number, number, number, number] };
  refreshHz?: number;
}

/** `fin-glass-capture check`: Screen Recording access, the session, the display and, with a title, the window. */
export function check(tool: string, title?: string): Check {
  const r = spawnSync(tool, ["check", ...(title === undefined ? [] : ["--title", title])], { encoding: "utf8", timeout: 30_000 });
  const line = r.stdout.trim().split("\n").at(-1);
  if (line === undefined || line === "") throw new Error(`fin-glass-capture check printed nothing (exit ${r.status}): ${r.stderr}`);
  return JSON.parse(line) as Check;
}

/**
 * The key of a build's inputs: the commit, the uncommitted changes (`git diff HEAD --binary`) and
 * the untracked files with their contents' hashes, of the whole tree. Not a list of inputs: the
 * Rust builds read files outside `crates/` (JSON limits, a TypeScript list, `include_str!` text and
 * shaders, submodules, the toolchain file), so any change rebuilds, which cargo makes a no-op when
 * it touches none of them.
 */
export function buildKey(t: { head: string; diff: string; untracked: ReadonlyArray<readonly [string, string]> }): string {
  const h = createHash("sha256").update(`${t.head}\n`).update(t.diff).update("\n");
  for (const [path, hash] of [...t.untracked].sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0))) h.update(`${path}\0${hash}\n`);
  return h.digest("hex");
}

/** A build is stale when one of its files is missing or its stamp is not the tree's key. */
export function staleBuild(b: { present: boolean; stamp: string | undefined; key: string }): boolean {
  return !b.present || b.stamp !== b.key;
}

/** `buildKey` of the checkout at `repo`, from git. */
export function treeKey(repo: string): string {
  const git = (args: string[], input?: string): string => {
    const r = spawnSync("git", args, { cwd: repo, encoding: "utf8", maxBuffer: 1 << 30, ...(input === undefined ? {} : { input }) });
    if (r.status !== 0) throw new Error(`git ${args.join(" ")}: ${r.stderr}`);
    return r.stdout;
  };
  const untracked = git(["ls-files", "--others", "--exclude-standard", "-z"]).split("\0").filter((p) => p !== "");
  const hashes = untracked.length === 0 ? [] : git(["hash-object", "--stdin-paths"], untracked.join("\n") + "\n").trim().split("\n");
  return buildKey({ head: git(["rev-parse", "HEAD"]).trim(), diff: git(["diff", "HEAD", "--binary", "--submodule=diff"]), untracked: untracked.map((p, i) => [p, hashes[i] ?? ""] as const) });
}

/**
 * Whether the tool's host time (ns) read between two of Node's `hrtime` reads lies between them
 * (`slackMs` either side): Node's `hrtime` is `mach_absolute_time` too, which the page mapping
 * relies on; how far outside it is when not.
 */
export function clockAgreement(beforeNs: number, toolNs: number, afterNs: number, slackMs = 2): { ok: boolean; outsideMs: number } {
  const outsideMs = Math.max(0, beforeNs - toolNs, toolNs - afterNs) / 1e6;
  return { ok: outsideMs <= slackMs, outsideMs };
}

/** Reads the tool's `clock` between two `hrtime` reads (`clockAgreement`). */
export function checkClock(tool: string): { ok: boolean; outsideMs: number } {
  const before = Number(process.hrtime.bigint());
  const r = spawnSync(tool, ["clock"], { encoding: "utf8", timeout: 30_000 });
  const after = Number(process.hrtime.bigint());
  const host = (JSON.parse(r.stdout.trim()) as { hostNs: number }).hostNs;
  return clockAgreement(before, host, after);
}

export interface Running {
  readonly child: ChildProcess;
  /** Stops the capture (SIGINT to its own pid) and waits for it; its exit code. */
  stop(): Promise<number | null>;
  /** Why it ended on its own (its exit and what it said), or undefined while it runs. */
  ended(): string | undefined;
}

/** Starts `fin-glass-capture capture` and resolves once its stream runs (its `ready` line). */
export async function startCapture(tool: string, args: readonly string[], timeoutMs = 30_000): Promise<Running> {
  const child = spawn(tool, ["capture", ...args], { stdio: ["ignore", "pipe", "pipe"] });
  let stdout = "";
  let stderr = "";
  child.stderr?.setEncoding("utf8").on("data", (d: string) => (stderr += d));
  // A spawn failure (no such file, not executable) is an exit too, with its reason in stderr.
  let end: string | undefined;
  const exited = new Promise<number | null>((done) => {
    child.once("exit", (code, signal) => {
      end = `exit ${code ?? signal}: ${stderr.trim() || stdout.trim()}`;
      done(code);
    });
    child.once("error", (e) => {
      stderr += `${e.message}\n`;
      end = `did not run: ${e.message}`;
      done(null);
    });
  });
  await new Promise<void>((ready, failed) => {
    const timer = setTimeout(() => failed(new Error(`the capture did not start in ${timeoutMs} ms: ${stderr}`)), timeoutMs);
    child.stdout?.setEncoding("utf8").on("data", (d: string) => {
      stdout += d;
      if (/"type":"ready"/.test(stdout)) {
        clearTimeout(timer);
        ready();
      }
    });
    void exited.then((code) => {
      clearTimeout(timer);
      failed(new Error(`the capture exited ${code} before it started: ${stderr || stdout}`));
    });
  });
  return {
    child,
    ended: () => end,
    async stop() {
      if (end === undefined) child.kill("SIGINT");
      const killer = setTimeout(() => child.kill("SIGKILL"), 15_000);
      const code = await exited;
      clearTimeout(killer);
      return code;
    },
  };
}

/**
 * A run's own folder: `<time>-<shell>` under `parent` (`FIN_GLASS_OUT`, when set and not empty), else under the cache
 * root's `glass-runs/`. Never the parent itself, so back-to-back runs keep their data apart.
 */
export function runFolder(o: { parent?: string | undefined; target: string; shell: string; at: Date }): string {
  return join(o.parent || join(o.target, "glass-runs"), `${o.at.toISOString().replace(/[:.]/g, "-")}-${o.shell}`);
}

/** What the page side of a run kept (`page.json` beside the capture's files). */
export interface PageRecord {
  shell: string;
  userAgent: string;
  title: string;
  /** The display constant the player ran with (`report.scheduler.display`). */
  display: { os: string; browser: string; offsetMs: number; measured: boolean; canvasLagRefreshes?: number };
  /** `hostMs − performance.now()` measured before and after the runs. */
  mapping: { before: { offsetMs: number; uncertaintyMs: number }; after: { offsetMs: number; uncertaintyMs: number } };
  /** Each run's window in page time and what the scheduler reported at its end. */
  runs: Array<{
    fromPerfMs: number;
    toPerfMs: number;
    played: number;
    displayDelayMs: number;
    probes: number;
    lateFrames: number;
    inPageBeeps: number;
    /** Each in-page beep: its first sample's context frame and when the page heard it (`getOutputTimestamp`, performance ms). */
    beeps?: Array<{ frame: number; perfMs: number }>;
    /** The playing frames between the first and the last drawn fresh, and how many of them never were (`framesSkipped`). */
    skipped?: { span: number; skipped: number };
    /** The player's own counts (`report.frames`): stale and late draws. */
    frames?: { drawn: number; stale: number; late: number; busy?: number };
    /** The run's rAFs, and those that wanted a new frame while a draw was in flight (the player's own count). */
    busy?: { rafs: number; busy: number };
    /** The frame events around each flash and every stale one (an older picture kept up; its `frame` is that picture's), and which were late. */
    flashDraws?: Array<{ frame: number; shown: string | null; stale: boolean; late: boolean; atMs: number; dueMs: number | null; rafMs?: number | null; holdUntilMs?: number | null }>;
    /**
     * The context's latencies at the run's end and the mean `contextTime × 1000 − performanceTime`
     * over the run's `getOutputTimestamp` pairs (#810; `budget-rows.ts` `play`), ms.
     */
    audio?: { outputLatencyMs: number | null; baseLatencyMs: number | null; timestampOffsetMs: number | null; pairs: number };
  }>;
  /** The Element Timing markers' entries. */
  marks: Array<{ id: number; presentationTime: number; renderTime: number }>;
  canvasRegion: string;
  markerRegion: string;
  /**
   * The timeline's first event and period (ms), so events are placed by time (`GlassInput.firstMs`),
   * and each event's first frame, so its first draw is found in `flashDraws`.
   */
  timeline?: { firstMs: number; periodMs: number; eventFrames?: number[]; fps?: string };
}

export interface RunResult {
  analysis: GlassAnalysis;
  /** The same run timed by the window server's display time instead of the sample's timestamp. */
  displayClock: GlassAnalysis;
  /**
   * The light at the panel the scheduler models: the refresh's timestamp plus scan-out to
   * mid-panel and panel response (`display-constants.ts`), which the capture cannot see.
   */
  panelModel: GlassAnalysis;
  /** The uncompensated offset's terms (spec 6 §30.7): light against the scheduler's due and composite times, sound against the page's heard time, the canvas split. */
  terms: GlassTerms;
  rows: Row[];
  capture: { start: unknown; stop: unknown; frames: number; audioBuffers: number; warnings: unknown[]; errors: unknown[]; lightOnsets: number; soundOnsets: number; markOnsets: number };
}

/** A run's folder (`capture.ndjson`, `audio.f32`, `page.json`) → the analysis and the rows. */
export function analyseRunDir(dir: string): RunResult {
  const page = JSON.parse(readFileSync(join(dir, "page.json"), "utf8")) as PageRecord;
  const c = parseCapture(readFileSync(join(dir, "capture.ndjson"), "utf8"), readFileSync(join(dir, "audio.f32")));
  const k = (page.mapping.before.offsetMs + page.mapping.after.offsetMs) / 2;
  const runs = page.runs.map((r) => ({ fromMs: r.fromPerfMs + k, toMs: r.toPerfMs + k }));
  const sound = soundOnsets(c.audio, c.samples);
  const markLight = lightOnsets(c.video, page.markerRegion);
  const marks = page.marks.filter((m) => m.presentationTime > 0).map((m) => ({ presentedMs: m.presentationTime + k }));
  const input = { sound, runs, constantMs: page.display.offsetMs, marks, markLight, ...(page.timeline === undefined ? {} : { firstMs: page.timeline.firstMs, periodMs: page.timeline.periodMs }) };
  const analysis = analyseGlass({ ...input, light: lightOnsets(c.video, page.canvasRegion, "pts") });
  const displayClock = analyseGlass({ ...input, light: lightOnsets(c.video, page.canvasRegion, "display"), markLight: lightOnsets(c.video, page.markerRegion, "display") });
  const light = lightOnsets(c.video, page.canvasRegion);
  const refreshHz = typeof c.start?.refreshHz === "number" ? c.start.refreshHz : 60;
  const lagMs = SCAN_OUT_FRACTION * (1000 / refreshHz) + PANEL_RESPONSE_MS;
  const panelModel = analyseGlass({ ...input, light: light.map((t) => t + lagMs) });
  // Each event's first fresh draw of its first flash frame, and every beep the page heard, on the host clock.
  const dues: FlashDue[] = [];
  const eventFrames = page.timeline?.eventFrames;
  page.runs.forEach((r, run) =>
    eventFrames?.forEach((frame, index) => {
      const d = r.flashDraws?.find((x) => x.frame === frame && !x.stale);
      if (d?.dueMs != null) dues.push({ run, index, dueMs: d.dueMs + k });
    }),
  );
  const beeps = page.runs.flatMap((r, run) => (r.beeps ?? []).map((b) => ({ run, heardMs: b.perfMs + k })));
  const terms = glassTerms(analysis.events, dues, beeps, { panelMs: lagMs, refreshMs: 1000 / refreshHz });
  return {
    analysis,
    displayClock,
    panelModel,
    terms,
    rows: glassRows(analysis, page, c.warnings.length, panelModel, terms),
    capture: { start: c.start, stop: c.stop, frames: c.video.length, audioBuffers: c.audio.length, warnings: c.warnings, errors: c.errors, lightOnsets: light.length, soundOnsets: sound.length, markOnsets: markLight.length },
  };
}

/** The frames from the first to the last of `frames` (each drawn fresh while playing), and how many of them are not among them. */
export function framesSkipped(frames: readonly number[]): { span: number; skipped: number } {
  if (frames.length === 0) return { span: 0, skipped: 0 };
  const span = Math.max(...frames) - Math.min(...frames) + 1;
  return { span, skipped: span - new Set(frames).size };
}

const value = (x: number, digits = 2): number | null => (Number.isFinite(x) ? round(x, digits) : null);

/** The glass rows: §14's compensated |offset| p95 (held out) gates under `FIN_STRICT_TIMING=1`. */
export function glassRows(a: GlassAnalysis, page: PageRecord, warnings: number, panel?: GlassAnalysis, terms?: GlassTerms): Row[] {
  const d = a.display;
  const term = (s: Stats | undefined): number | null => (s === undefined || s.n === 0 ? null : value(s.p50));
  const drift = page.mapping.after.offsetMs - page.mapping.before.offsetMs;
  const span = page.runs.reduce((n, r) => n + (r.skipped?.span ?? 0), 0);
  const skipped = page.runs.reduce((n, r) => n + (r.skipped?.skipped ?? 0), 0);
  const rafs = page.runs.reduce((n, r) => n + (r.busy?.rafs ?? 0), 0);
  const busy = page.runs.reduce((n, r) => n + (r.busy?.busy ?? 0), 0);
  const steps = terms?.soundVsHeardSteps;
  const perRun = (f: (a: NonNullable<PageRecord["runs"][number]["audio"]>) => number | null) => runSteps(page.runs.map((r, run) => ({ run, value: r.audio === undefined ? Number.NaN : (f(r.audio) ?? Number.NaN) })));
  const latency = perRun((a) => a.outputLatencyMs);
  const base = perRun((a) => a.baseLatencyMs);
  const offset = perRun((a) => a.timestampOffsetMs);
  const median = (r: typeof latency): number => quantile(r.perRun.map((x) => x.p50), 0.5);
  return [
    // Spec §14's preview row: both columns are 16 ms.
    { name: "avOffsetGlassP95Ms", unit: "ms", value: value(a.compensated.held.absP95), strict: 16, reference: 16, note: "compensated, held-out half" },
    { name: "avOffsetGlassP50Ms", unit: "ms", value: value(a.compensated.held.p50), note: "compensated, held-out half" },
    { name: "avOffsetGlassUncompensatedP95Ms", unit: "ms", value: value(a.uncompensated.all.absP95) },
    { name: "avOffsetGlassUncompensatedP50Ms", unit: "ms", value: value(a.uncompensated.all.p50) },
    { name: "glassEventsHeld", unit: "events", value: a.compensated.held.n },
    { name: "glassEventsAll", unit: "events", value: a.uncompensated.all.n },
    { name: "glassUnpaired", unit: "events", value: a.unpaired.light + a.unpaired.sound },
    // The constant that centres the fit half (offset falls by ĉ − c₀). Not a display constant: it
    // takes up every term of the uncompensated offset at once (spec 6 §30.7, the rows below).
    { name: "displayConstantCentredMs", unit: "ms", value: value(a.compensated.displayConstantMs, 3), note: `played with ${page.display.offsetMs} ms; every term of the offset, not the display alone` },
    // The uncompensated offset's terms (spec 6 §30.7), medians over the kept events. Light against
    // the composite time the scheduler predicted (due less scan-out and panel response): any lag of
    // the canvas path it did not model. Light against due itself: that, plus the capture's scan-out
    // vsync standing in for mid-panel light. Sound against the page's heard time: the capture's
    // audio clock. The canvas split: first draws a refresh earlier than the rest (≈0 with the hold).
    { name: "glassLightVsCompositeMs", unit: "ms", value: term(terms?.lightVsComposite), note: `light − (due − scan-out − panel response), ${terms?.lightVsComposite.n ?? 0} events` },
    { name: "glassLightVsDueMs", unit: "ms", value: term(terms?.lightVsDue), note: `light − due (the first draw's displayAtMs), ${terms?.lightVsDue.n ?? 0} events` },
    { name: "glassSoundVsHeardMs", unit: "ms", value: term(terms?.soundVsHeard), note: `sound − the page's heard time, ${terms?.soundVsHeard.n ?? 0} events` },
    { name: "glassCanvasEarlyShare", unit: "", value: terms === undefined || terms.canvasEarly.n === 0 ? null : value(terms.canvasEarly.share, 3), note: `first draws lit a refresh before the predicted composite, of ${terms?.canvasEarly.n ?? 0}` },
    // How S − H moves between runs (#810, spec 6 §30.7): Chromium's output stepped 256 frames
    // (+5.33 ms) later than `getOutputTimestamp` said at a resume, for the rest of the session.
    // Per-run medians; recorded, not gated.
    { name: "glassSoundVsHeardRunRangeMs", unit: "ms", value: steps === undefined ? null : value(steps.rangeMs), note: `max − min of the per-run S − H medians over ${steps?.perRun.length ?? 0} runs; last − first ${steps === undefined ? "—" : (value(steps.firstToLastMs) ?? "—")} ms` },
    { name: "glassSoundVsHeardMaxStepMs", unit: "ms", value: steps === undefined ? null : value(steps.maxStepMs), note: "the largest run-to-run change of the per-run S − H median, signed (256 frames at 48 kHz: 5.33 ms)" },
    // What the context said of itself, per run: its latencies, and its timestamp line's offset
    // (a context kept running holds it; a suspend moves it by the time suspended).
    { name: "glassOutputLatencyMs", unit: "ms", value: latency.perRun.length === 0 ? null : value(median(latency), 3), note: `median of ${latency.perRun.length} runs, range ${value(latency.rangeMs, 3) ?? "—"} ms; baseLatency ${base.perRun.length === 0 ? "—" : value(median(base), 3)} ms` },
    { name: "glassTimestampOffsetMaxStepMs", unit: "ms", value: offset.perRun.length < 2 ? null : value(offset.maxStepMs, 3), note: `run-to-run change of the mean contextTime × 1000 − performanceTime, largest in size, over ${offset.perRun.length} runs` },
    // Element Timing `presentationTime − glass time` of the DOM markers (the definition of `offsetMs`).
    d === undefined || d.offsetsMs.length === 0
      ? { name: "displayConstantMeasuredMs", unit: "ms", value: null, note: "no Element Timing marker paired with its glass onset" }
      : { name: "displayConstantMeasuredMs", unit: "ms", value: value(d.constantMs, 3), note: `fit half of ${d.offsetsMs.length} markers; held half median ${value(d.held.p50, 3)} ms` },
    { name: "avOffsetGlassP95MsMeasuredConstant", unit: "ms", value: d === undefined ? null : value(d.compensatedHeld.absP95), note: "held-out half, the measured constant in place of the played one" },
    // Against the modelled panel time, the measured constant in place, no fitted shift (recorded).
    // Not a viewer's estimate: the capture's audio clock and the canvas lag are in it too (§30.7).
    { name: "avOffsetGlassPanelModelP95Ms", unit: "ms", value: panel?.display === undefined ? null : value(panel.display.compensatedHeld.absP95), note: "light + scan-out + panel response; held-out half" },
    { name: "avOffsetGlassPanelModelP50Ms", unit: "ms", value: panel?.display === undefined ? null : value(panel.display.compensatedHeld.p50) },
    // Playing frames never drawn fresh, for any reason: a draw in flight, a stale stand-in, the
    // provider skipping ahead, a dropped rAF. Recorded, not gated.
    { name: "glassFramesSkippedFraction", unit: "", value: span === 0 ? null : value(skipped / span, 4), note: `${skipped} of ${span} frames at ${page.timeline?.fps ?? "30"} fps` },
    // rAFs that wanted a new frame while a draw (held or drawing) was still in flight: the frames
    // the draw path itself cost, the canvas hold's included (spec 6 §30.7). Recorded, not gated.
    { name: "glassRafsBusyFraction", unit: "", value: rafs === 0 ? null : value(busy / rafs, 4), note: `${busy} of ${rafs} rAFs` },
    // Half the tightest round trip: a loaded host widens it, so it gates only loosely.
    { name: "clockMappingUncertaintyMs", unit: "ms", value: value(Math.max(page.mapping.before.uncertaintyMs, page.mapping.after.uncertaintyMs), 3), ci: 5 },
    // The two mappings' disagreement beyond both their uncertainties: one clock gives 0.
    { name: "clockMappingDriftMs", unit: "ms", value: value(Math.max(0, Math.abs(drift) - page.mapping.before.uncertaintyMs - page.mapping.after.uncertaintyMs), 3), ci: 1 },
    { name: "captureWarnings", unit: "", value: warnings, note: "the window was covered during the capture" },
  ];
}

if (process.argv[1] !== undefined && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const dir = process.argv[2];
  if (dir === undefined) {
    console.error("usage: node packages/preview/harness/glass-run.ts <run folder>");
    process.exit(2);
  }
  const r = analyseRunDir(dir);
  console.log(JSON.stringify({ capture: r.capture, rows: r.rows, summary: { uncompensated: r.analysis.uncompensated, compensated: r.analysis.compensated, display: r.analysis.display, displayClock: r.displayClock.compensated, panelModel: r.panelModel.display?.compensatedHeld, terms: r.terms }, events: r.analysis.events }, null, 2));
}
