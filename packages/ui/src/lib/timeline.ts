/** How a timeline maps time to width: frames per second and pixels per second. */
export type TimeScale = { fps: number; pxPerSecond: number };

/** A span on a track, in frames. */
export type ClipSpan = { start: number; duration: number };

/** A horizontal box, in pixels from the start of the timeline. */
export type ClipBox = { x: number; width: number };

export type LaidClip<T extends ClipSpan> = ClipBox & { clip: T };

/** `labelled` is false on minor ticks and on a major tick whose timecode would not fit before the end. */
export type RulerTick = { frame: number; x: number; major: boolean; labelled: boolean };

function usable(scale: TimeScale): boolean {
  return Number.isFinite(scale.fps) && scale.fps > 0 && Number.isFinite(scale.pxPerSecond) && scale.pxPerSecond > 0;
}

/** The pixel offset of a frame. */
export function framesToPx(frames: number, scale: TimeScale): number {
  if (!usable(scale) || !Number.isFinite(frames)) return 0;
  return (frames / scale.fps) * scale.pxPerSecond;
}

/** The whole frame under a pixel offset, never before frame 0. */
export function pxToFrames(px: number, scale: TimeScale): number {
  if (!usable(scale) || !Number.isFinite(px)) return 0;
  return Math.max(0, Math.round(Math.floor(px) / scale.pxPerSecond * scale.fps));
}

/** Where a span sits and how wide it is. */
export function clipBox(span: ClipSpan, scale: TimeScale): ClipBox {
  return {
    x: framesToPx(Math.max(0, span.start), scale),
    width: framesToPx(Math.max(0, span.duration), scale),
  };
}

/** The clips of one track in time order, each with its box. A clip is never narrower than `minWidth`. */
export function layoutClips<T extends ClipSpan>(clips: readonly T[], scale: TimeScale, minWidth = 2): LaidClip<T>[] {
  return [...clips]
    .sort((a, b) => a.start - b.start)
    .map((clip) => {
      const box = clipBox(clip, scale);
      return { clip, x: box.x, width: Math.max(minWidth, box.width) };
    });
}

/** The last frame any clip on any track reaches. */
export function timelineEnd(tracks: readonly { clips: readonly ClipSpan[] }[]): number {
  let end = 0;
  for (const track of tracks) {
    for (const clip of track.clips) end = Math.max(end, clip.start + clip.duration);
  }
  return end;
}

const FRAME_STEPS = [1, 2, 5, 10];
const SECOND_STEPS = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600];
const MINOR_DIVISORS = [4, 5, 2];
const MIN_MINOR_PX = 8;

/**
 * The ruler's tick steps, in frames: the smallest round step whose major ticks
 * are at least `minMajorPx` apart, and a minor step that divides it.
 */
export function tickStep(scale: TimeScale, minMajorPx = 96): { major: number; minor: number } {
  if (!usable(scale) || !Number.isInteger(scale.fps)) return { major: 1, minor: 1 };
  const steps = [...FRAME_STEPS.filter((f) => f < scale.fps), ...SECOND_STEPS.map((s) => s * scale.fps)];
  const major = steps.find((step) => framesToPx(step, scale) >= minMajorPx) ?? steps[steps.length - 1] ?? scale.fps;
  const divisor = MINOR_DIVISORS.find((d) => major % d === 0 && framesToPx(major / d, scale) >= MIN_MINOR_PX);
  return { major, minor: divisor === undefined ? major : major / divisor };
}

/**
 * Every tick from `from` to `to` (frames, inclusive), major ticks marked.
 * Pass `labelPx`, the room a tick's timecode needs, to leave the label off a
 * tick so close to the end that the text would be cut.
 */
export function rulerTicks(from: number, to: number, scale: TimeScale, minMajorPx = 96, labelPx = 0): RulerTick[] {
  if (!usable(scale) || !(to >= from)) return [];
  const { major, minor } = tickStep(scale, minMajorPx);
  const end = framesToPx(to, scale);
  const ticks: RulerTick[] = [];
  for (let frame = Math.ceil(Math.max(0, from) / minor) * minor; frame <= to; frame += minor) {
    const x = framesToPx(frame, scale);
    const isMajor = frame % major === 0;
    ticks.push({ frame, x, major: isMajor, labelled: isMajor && x + labelPx <= end });
  }
  return ticks;
}

/** The box of a transition centred on the cut at `cut`, `duration` frames long. */
export function transitionBox(cut: number, duration: number, scale: TimeScale): ClipBox {
  const start = Math.max(0, cut - duration / 2);
  const end = Math.max(start, cut + duration / 2);
  return { x: framesToPx(start, scale), width: framesToPx(end - start, scale) };
}

/** What `seekByKey` needs to know about the playhead. */
export type SeekState = {
  frame: number;
  /** The last frame of the timeline. */
  duration: number;
  fps: number;
  shift?: boolean | undefined;
  /** The timeline runs right to left, so the left arrow moves forward. */
  rtl?: boolean | undefined;
};

/** How far the page keys move the playhead, in seconds. */
const PAGE_SECONDS = 5;

/**
 * The frame a key sends the playhead to, as a slider would: an arrow moves a
 * frame (a second with Shift), the page keys five seconds, Home and End the
 * ends. Undefined for a key that does not move it.
 */
export function seekByKey(key: string, { frame, duration, fps, shift = false, rtl = false }: SeekState): number | undefined {
  const step = shift ? fps : 1;
  const forward = rtl ? "ArrowLeft" : "ArrowRight";
  const back = rtl ? "ArrowRight" : "ArrowLeft";
  const next =
    key === forward || key === "ArrowUp" ? frame + step
    : key === back || key === "ArrowDown" ? frame - step
    : key === "PageUp" ? frame + fps * PAGE_SECONDS
    : key === "PageDown" ? frame - fps * PAGE_SECONDS
    : key === "Home" ? 0
    : key === "End" ? duration
    : undefined;
  return next === undefined ? undefined : Math.min(Math.max(0, duration), Math.max(0, next));
}
