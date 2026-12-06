import type { HTMLAttributes, SVGAttributes } from "react";
import { cn } from "../lib/cn.ts";
import { hueStyle, type Hue } from "../lib/hue.ts";
import { framesToShortTimecode } from "../lib/timecode.ts";
import { resamplePeaks, waveformPath } from "../lib/waveform.ts";

export type WaveformProps = Omit<SVGAttributes<SVGSVGElement>, "children"> & {
  /** Loudness over time, each value 0..1. */
  peaks: readonly number[];
  /** How many points to draw; defaults to one per peak. */
  points?: number | undefined;
  /** Accessible name. Leave out when the strip sits inside a named clip. */
  title?: string | undefined;
};

/** An audio waveform strip. It stretches to its box and takes the text colour. */
export function Waveform({ peaks, points, title, className, ...rest }: WaveformProps) {
  const drawn = points === undefined ? [...peaks] : resamplePeaks(peaks, points);
  const width = Math.max(1, drawn.length);
  return (
    <svg
      viewBox={`0 0 ${width} 100`}
      preserveAspectRatio="none"
      className={cn("block h-8 w-full", className)}
      fill="currentColor"
      role={title === undefined ? "presentation" : "img"}
      aria-hidden={title === undefined ? true : undefined}
      aria-label={title}
      {...rest}
    >
      <path d={waveformPath(drawn, width, 100, 2)} />
    </svg>
  );
}

export type CaptionCueProps = Omit<HTMLAttributes<HTMLSpanElement>, "children"> & {
  /** What is said. */
  text: string;
  /** Where the cue starts, in frames. */
  start: number;
  fps?: number | undefined;
  /** The cue under the playhead. */
  active?: boolean | undefined;
  /** The branch whose agent wrote or changed the cue. */
  hue?: Hue | undefined;
};

/** One caption cue: when it starts and what it says. */
export function CaptionCue({ text, start, fps = 24, active = false, hue, className, style, ...rest }: CaptionCueProps) {
  return (
    <span
      className={cn(
        "inline-flex h-7 max-w-full items-center gap-2 rounded-full border px-2.5",
        active ? "border-master bg-master-wash text-ink" : "border-line bg-room-850 text-ink-muted",
        className,
      )}
      style={hue === undefined ? style : { ...hueStyle(hue), ...style }}
      data-active={active ? "" : undefined}
      {...rest}
    >
      {hue !== undefined ? <span aria-hidden="true" className="size-1.5 shrink-0 rounded-full bg-(--hue)" /> : null}
      <span dir="ltr" className="type-code shrink-0 text-[0.6875rem] text-ink-muted">
        {framesToShortTimecode(start, fps)}
      </span>
      <span className="type-ui truncate">{text}</span>
    </span>
  );
}
