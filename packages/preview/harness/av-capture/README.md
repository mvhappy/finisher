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

- Capture: an `SCStream` on the player window (`SCContentFilter(desktopIndependentWindow:)`),
  `minimumFrameInterval` of one display refresh, `capturesAudio = true` on the same stream.
  Video and audio sample buffers then share one host clock (`CMSampleBuffer` presentation
  timestamps in `mach_absolute_time`).
- Light time: the frame's presentation timestamp. Sound time: the audio buffer's presentation
  timestamp plus the onset index ÷ 48 000.
- `getOutputTimestamp` already includes CoreAudio's output latency. Never add `outputLatency`.
- Measured (arch §27.2, M-series, 60 Hz): Element Timing `presentationTime` is **1.75 ms after**
  the real display time; compensated |offset| p95 **7.4 ms** (held out). About 2 % of events show
  a one-refresh window-server slip. They are kept in the p95.
- Re-measure the display constant (`src/clock/display-constants.ts`) on each new macOS host
  (Task 24), on an M-series Mac and on an 8 GB M1 (the D31 minimum).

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
