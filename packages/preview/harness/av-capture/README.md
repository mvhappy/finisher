# A/V latency on the glass (host procedures)

CI measures A/V sync on the page's own clocks (`specs/av-sync.spec.ts`: the audio clock against
the presented frame time, arch §12.7's ±1 frame at 30 fps). Spec §14's preview row,
**compensated |offset| p95 ≤ 16 ms**, is a measurement of light and sound leaving the machine. It
needs a real display, a real audio device and the OS's capture APIs, so it runs on hosts only (6F
Tasks 24–26), with `FIN_STRICT_TIMING=1`. These are the procedures arch §27.2 measured with.

Sign convention (arch §27.2): **offset = sound − light**, positive when the audio is late.

## What is played

The generated flash/beep timeline (`../flash-beep.ts`; `fin-media::testing::sync`'s pattern): a
whole white frame and a 1 kHz cosine burst that start at the same exact rational time (default
every second from 1/2 s, two frames long at 30 fps, on a 12 s timeline). Each event falls exactly on
a frame start and a 48 kHz sample, and every other frame is black. `flashBeepProject` in
`../budgets.ts` builds it as a project: a white PNG per flash, the beeps' WAV on an audio track.
Play it in the real player (`window.__harness.budgets`) in a visible window at the display's
native refresh rate, with nothing else on screen over the canvas.

The detectors are the same on every host:

- **Light:** the mean luma of the canvas's region in each captured frame. A flash is a frame above
  the midpoint of black and white (`flashFrames`). Its time is the capture's presentation
  timestamp for that frame, in the OS's display time.
- **Sound:** the captured output (loopback, never a microphone) of one channel. A beep is the
  first sample at or above half the peak, with none in the 250 ms before it (`beepOnsets`). Its
  time is the capture buffer's host time plus the sample's index at 48 kHz.
- Pair each flash with the nearest beep. Report the per-event offsets, their median, and
  |offset| p95. Leave out the first two events of a run (the scheduler is still measuring the
  pipeline depth).
- Hold out half of the events when choosing a display constant. Report compensated numbers on
  the other half only, as arch §27.2 did.

## macOS: ScreenCaptureKit

- Capture: ScreenCaptureKit on the player window, audio at 48 kHz. `minimumFrameInterval` is
  half a display refresh: frames come only when the window changes, so the interval is never the
  limit, and one refresh exactly would drop a frame whenever the capture's clock and the
  display's beat against each other. Video and audio sample buffers share one host clock (`CMSampleBuffer`
  presentation timestamps in `mach_absolute_time`, the clock of Node's `process.hrtime` and of
  Chromium's `performance.now()` on macOS).
- Video: the display's composite with only the player window in it, cropped to the window
  (`SCContentFilter(display:including:)` and `sourceRect`). Its timestamps fall on the display's
  refreshes. A `desktopIndependentWindow` filter's do not: they are when the window server takes
  the window's surface, a few ms off the refresh grid either way (measured 2026-11-28 on the M4
  host below: marker onsets spread over 12 ms within one refresh, against 0.1 ms on the composite).
- Audio: the display's whole output on a second stream of the same clock. A window filter's audio
  is that window's app only, and Chromium plays its audio in a helper process: the window
  filter captured buffers of silence (peak 0) while the page beeped. Nothing else may make sound
  during a run. Use the built-in speakers or a wired output, never Bluetooth or AirPlay (their
  latency is not what §14 measures, arch §27.2's open item).
- Whether the audio timestamps are when the sound leaves the device or when the system mixer took
  it is not documented. If the latter, the output device's latency is in every offset alike: the
  centred row (below) absorbs it, the uncompensated median carries it. `glassSoundVsHeardMs`
  (below) measures it against the page's own heard time; spec 6 §30.7 infers about −12.7 ms (the
  mix tap) and owes the confirmation to one capture.
- Light time: the frame's presentation timestamp. Sound time: the audio buffer's presentation
  timestamp plus the onset index ÷ 48 000.
- `getOutputTimestamp` already includes CoreAudio's output latency. Never add `outputLatency`.
- Measured (arch §27.2, M-series, 60 Hz): Element Timing `presentationTime` is **1.75 ms after**
  the real display time; compensated |offset| p95 **7.4 ms** (held out). About 2 % of events show
  a one-refresh window-server slip. They are kept in the p95.
- Measured with this tool (6F Task 24, 2026-11-29, Apple M4, built-in 60 Hz, Chromium; spec 6
  §30.7): `presentationTime` **0.54 ms before** the glass (523 markers), now the macOS row of
  `display-constants.ts`; compensated p95 **24.6 ms**, a fail, from a repeatable one-refresh
  slip of two flashes in most runs (§30.7 has the analysis).
- The render worker's canvas reaches the composite a refresh after the DOM probe the scheduler
  times (spec 6 §30.7, 2026-11-29, Chromium and Electron), which Element Timing cannot see:
  `canvasLagRefreshes` is 1 in the macOS rows of `display-constants.ts` (at 60 Hz). It is a race
  per draw (0 or 1 refresh), so the player also holds each playing draw until just after the
  first vsync after rAF (`Tick.holdUntilMs`).
- Re-measure the display constant (`src/clock/display-constants.ts`) on each new macOS host
  (Task 24), on an M-series Mac and on an 8 GB M1 (the D31 minimum).

### Running it (Task 24's tool)

`pnpm --filter @finisher/preview glass` runs the whole procedure in headed Chromium:

1. builds the capture tool (`GlassCapture.swift`, with `swiftc`, into the checkout's part of the
   cache root, `glass/`), checks Playwright's headed Chromium is installed, and runs the tool's `check`: Screen Recording access for the process that runs it,
   the session unlocked and on the console, the display awake. Any of them missing stops the run here;
2. rebuilds fin-node (cargo, release, minutes when cold) and the wasm unless its stamp
   (in the cache root's `glass/stamps/`) names this tree: the commit, the uncommitted changes and
   the untracked files, as the Rust builds read inputs outside `crates/` too; then the preview.
   `--prepare` does steps 1–2 only, so they can run before the session;
3. runs `../specs/glass.spec.ts` with `FIN_GLASS=1 FIN_STRICT_TIMING=1`: a harness server, the
   flash/beep project, the real player on a 640 × 360 canvas in a visible window brought to the
   front, its own window size and scale (no emulated viewport), the tool's clock checked against
   Node's, the capture started on that window (it waits up to a minute, saying which window covers
   the player, and refuses a covered one), then 20 runs
   of the 12 s timeline from 0, a second apart, and the analysis.

Options after `--`: `--shell electron` (or `electron-open-codecs`; the window is shown in front
with `FIN_HARNESS_SHOW=1`), `--runs N`, `--fps 60` (the flash/beep timeline at 60 fps instead of
30: every rAF then needs a new frame). Two rows count what is lost: `glassFramesSkippedFraction`,
the playing frames never drawn fresh for any reason (a draw in flight, a stale stand-in, the
provider skipping ahead, a dropped rAF); and `glassRafsBusyFraction`, the player's own count of
rAFs that wanted a new frame while a draw (held or drawing) was still in flight, which is what
the draw path, the canvas hold included, costs. `--resumes N` plays the timeline from 0 for
0.6 s, N times, each after a pause, before the measured runs (#810's stress: one glass check
after many plays after a pause); `--suspend` also suspends the context at every pause, those
and the measured runs', so every play resumes it (the path a pause past 25 s or a hidden page
takes, and what every pause did before #810). `--pause-ms MS` is the pause between measured
runs (default 1000): past 25 000 the player itself suspends the context and resumes it at the
next run, and near 30 000 Chromium would have moved a running silent context to a fake sink
(spec 6 §30.7), so a few runs at 26 000 or 35 000 measure the long-pause path; `--warmup N`
plays N whole runs, unmeasured, before the capture, so the first measured run is not the cold
start (a 4-run long-pause row is otherwise its first run's). `--power-check` runs the power check
instead (`../specs/power.spec.ts`, Chromium only, no capture tool, about 3 minutes): the player
plays 2 s and pauses, then `pmset -g assertions` is read once a second for 70 s, once with the
page shown and once with it hidden 5 s after the pause (emulated in the page: under Playwright
the page stays `visible` through a minimised window or a background tab; the test fails unless
the page saw `hidden` and the context suspended within 2 s); each writes `timeline.ndjson` (the
audio-output assertions per process, the context's state, the page's visibility) and
`summary.json` to a folder of its own beside the glass runs and prints one line (held from the
pause until N s; released at N s). `--video window` and `--audio window` (the other
filters, above). 20 runs take about 5 minutes after the server is up; the whole command takes 6–8
minutes with the builds done. The capture stops by itself (exit 3) if the session locks or the
display sleeps, holds a display-sleep assertion while it runs, and records a warning for every
second another window covered the player.

The person at the Mac: the session unlocked and the display awake from the start to the end,
nothing touched (no window moved over the player, no other app making sound), the output device
the one to measure and not muted (system volume does not change the capture). Record the output
device and the display's refresh rate.

Each run keeps its raw data in a folder of its own, `<time>-<shell>/`, under `glass-runs/` of the
checkout's cache root, or under `FIN_GLASS_OUT` (a parent folder: back-to-back runs never
overwrite each other): `capture.ndjson` (every frame's timestamps and region lumas, every audio
buffer's), `audio.f32` (the mono output), `page.json` (the run windows, the scheduler's report,
the Element Timing markers, the clock mapping) and `result.json`. The rows print and go to the
test's JSON output as every row does (`budgets.ts` `record`). A kept folder is analysed again with
`node packages/preview/harness/glass-run.ts <folder>`.

What the rows are (`../glass.ts`, `../glass-run.ts`):

- `avOffsetGlassP95Ms` (§14's row, gated at 16 ms under `FIN_STRICT_TIMING=1`): |offset| p95 of
  the held-out half, shifted by the median of the fit half, so it is the spread of the held-out
  offsets around the fit half's median, not their distance from zero: the constant chosen on the fit half
  is the one that centres it (`displayConstantCentredMs` = the played constant + that median).
  The shift is applied to the measured offsets; the player picks frames a refresh at a time, so
  a rerun with a new constant in `display-constants.ts` is the check of it.
- `displayConstantMeasuredMs`: the display constant by its definition, Element Timing
  `presentationTime` − glass time, of a DOM marker (a fresh `elementtiming` text element, white,
  every 30 rAFs, beside the canvas) whose glass time is its own region's onset; `presentationTime`
  is mapped to the host clock through Node's `hrtime` (`clockMappingUncertaintyMs`: half the
  tightest of 60 round trips, before and after the runs; `clockMappingDriftMs`). The median of the
  fit half; `avOffsetGlassP95MsMeasuredConstant` is the held half with it in place of the played one.
  This is the number for `display-constants.ts`, not the centred one: the capture's light time is
  the refresh's timestamp, while the scheduler aims at mid-panel plus panel response
  (`SCAN_OUT_FRACTION`, `PANEL_RESPONSE_MS`), about 13 ms later at 60 Hz, which the centring
  absorbs. `avOffsetGlassPanelModelP95Ms` is the held half against that modelled panel time, with
  the measured constant and no fitted shift. It is not a viewer's estimate: the capture's audio
  clock and any canvas lag the scheduler did not model are in it too.
- `displayConstantCentredMs` is not a display constant either: it takes up every term of the
  uncompensated offset at once. Spec 6 §30.7 splits it into three, and these rows show each in
  every run (medians over the kept events, `glassTerms` in `../glass.ts`; null when the page record
  has no event frames or heard beeps, as in the runs before these rows):
  - `glassLightVsCompositeMs`: light − (due − scan-out − panel response), the glass against the
    composite time the scheduler predicted for a flash's first fresh draw (`due` is its
    `displayAtMs`, in `page.json`'s `flashDraws`, found by the event's first frame,
    `timeline.eventFrames`). Near 0 when the scheduler models the canvas path; a refresh (16.7 ms
    at 60 Hz) when it misses a lag such as the canvas's (term b).
  - `glassLightVsDueMs`: light − due. That, less scan-out to mid-panel and panel response
    (−13.3 ms at 60 Hz), which the capture's light time, the scan-out vsync, does not include
    (term a, an artefact of the capture).
  - `glassSoundVsHeardMs`: sound − the page's heard time of the same beep (`runs[].beeps`, each
    beep's `perfMs` from `getOutputTimestamp` through the tap), both on the host clock: where the
    capture's audio timestamps are against what the player believes is heard (term c). About
    −12.7 ms if the capture times the system mixer's tap (§30.7's inference); near 0 if it times
    the device's output, and then a −12.7 ms left in the uncompensated median is the player's own
    audio clock.
  - `glassCanvasEarlyShare`: the share of first flash draws whose light is more than half a
    refresh before the predicted composite (`glassLightVsCompositeMs`' per-event value), i.e. on
    the probe's refresh instead of the one after. Against the prediction, not the run's median,
    so most draws early still reads as early. The canvas's lag is a race on macOS (spec 6
    §30.7): with the player's hold it should be 0. `flashDraws` keeps each draw's `rafMs` and
    `holdUntilMs` too.
- How S − H moves between runs (#810, spec 6 §30.7: Chromium's output stepped 256 frames later
  than `getOutputTimestamp` said at a resume, for the rest of the session), recorded, not gated:
  `glassSoundVsHeardRunRangeMs` (max − min of the per-run S − H medians; its note has last −
  first) and `glassSoundVsHeardMaxStepMs` (the largest run-to-run change, signed; 5.33 ms is
  256 frames). Each run's `page.json` record keeps `audio`: the context's `outputLatency` and
  `baseLatency` at its end and the mean `contextTime × 1000 − performanceTime` over its
  `getOutputTimestamp` pairs; `glassOutputLatencyMs` (the median, its range and `baseLatency` in
  the note) and `glassTimestampOffsetMaxStepMs` (that offset's largest run-to-run change: a
  context kept running holds it, a suspend moves it by the time suspended) read them.
- A run that stops early (the tool exits, the session locks) still writes `page.json` and, when
  the analysis can run, `result.json`, so the folder can be analysed again; the loop stops at the
  next run once the tool has ended.
- `clockMappingDriftMs` is the two mappings' disagreement beyond both their uncertainties (one
  clock gives 0; gated at 1 ms); `clockMappingUncertaintyMs` gates only loosely (5 ms), as a
  loaded host widens the round trips. Events are placed in their run by time since its start, so
  a flash the capture missed does not move which ones the first-two rule leaves out.
- `result.json` also has the run timed by the window server's display time (`displayClock`;
  on the composite it equals the presentation timestamp) and every event's offset.
- A smoke check of the tool on the M4 host (2026-11-28, a plain page, not the player): the
  markers' `presentationTime` fell on the refresh grid, the composite's onsets 0.1 ms within it,
  and `presentationTime` − glass was 3.08 ms (17 markers) with one-refresh slips. Not a
  measurement of the constant: the owner-present run is.

## Windows 11: Windows.Graphics.Capture and WASAPI loopback

- Light: a `GraphicsCaptureSession` on the player window
  (`GraphicsCaptureItem.CreateFromWindowId`), frames read from a `Direct3D11CaptureFramePool`.
  Each frame's `SystemRelativeTime` is QPC time.
- Sound: WASAPI loopback (`AUDCLNT_STREAMFLAGS_LOOPBACK`) on the default render endpoint at
  48 kHz. `IAudioCaptureClient::GetBuffer`'s `pu64QPCPosition` gives each packet's QPC time.
- Both are on the QPC clock, so the offset is a subtraction.
- Measured (arch §27.2, RX 9070 XT, 144 Hz): Element Timing `presentationTime` is **4.8 ms
  before** the real display time. Uncompensated |offset| p95 is 13.9 ms, because frames reach
  the glass a steady 2 refreshes after rAF. Compensated p95 is **9.1 ms** (held out).
  `getOutputTimestamp` includes the WASAPI output latency there too (−0.97 ms against the OS
  play time).
- The audio clock steps every 10 ms on Windows. The scheduler interpolates it (Task 15's
  `audio_clock_interpolated_between_callbacks`). Check the interpolation on the captured run:
  the offsets carry no 10 ms sawtooth.
- Task 25 re-measures on the RX-class desktop and on a UHD 620-class iGPU (the D31 minimum).
  On a hybrid-GPU machine, also record which GPU Chromium took.

## Linux: PipeWire capture (owed)

Not measured yet (arch §27.11's open item; 6F Task 26). The intended method:

- Light: the xdg-desktop-portal ScreenCast portal on Wayland, or the PipeWire screen-capture
  node on X11. Each buffer's `spa_meta_header.pts` is in `CLOCK_MONOTONIC`.
- Sound: a PipeWire monitor stream of the default sink at 48 kHz. Each buffer's time is from
  `pw_stream_get_time_n`, also on `CLOCK_MONOTONIC`.
- Until a physical check validates the method (a 240 fps phone recording of the panel and the
  speaker), the numbers are informational. Record the method beside them. Until then, Linux's
  display constant stays `0` with `measured: false`.
- Run on a real desktop session (X11 with arch §27.2's switches, and Wayland with none), not in
  CI's headless shell.

## Recording

Write the per-event offsets and the summary into the host task's record (the spec's measured
tables, Task 27). Record: OS and build, browser or Electron build, GPU and adapter, display
refresh, audio device, the display constant used, the uncompensated and compensated p50 and p95,
and the held-out split.
