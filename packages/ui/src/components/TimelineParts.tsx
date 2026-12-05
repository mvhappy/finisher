import type { CSSProperties, HTMLAttributes, KeyboardEvent, PointerEvent } from "react";
import { FOCUS_INK } from "../lib/styles.ts";
import { cn } from "../lib/cn.ts";
import { hueStyle, type Hue } from "../lib/hue.ts";
import { framesToPx, pxToFrames, rulerTicks, seekByKey, transitionBox, type ClipBox, type TimeScale } from "../lib/timeline.ts";
import { framesToShortTimecode, framesToTimecode } from "../lib/timecode.ts";
import { Waveform } from "./Waveform.tsx";

export type TrackKind = "video" | "audio" | "caption";

/** The fill of a clip no agent touched, by the kind of its track: one grey here, three colours a plugin theme can set. */
const KIND_FILL: Record<TrackKind, string> = {
  video: "bg-clip-video",
  audio: "bg-clip-audio",
  caption: "bg-clip-caption",
};

export type TimelineClipData = {
  id: string;
  /** The clip's name, or for a caption the words it shows. */
  name: string;
  /** Where the clip starts on the timeline, in frames. */
  start: number;
  /** How long it runs, in frames. */
  duration: number;
  /** The branch whose agent touched this clip. Leave out for the person's own cut. */
  hue?: Hue | undefined;
  selected?: boolean | undefined;
  /** Audio: loudness over time, each value 0..1. */
  peaks?: readonly number[] | undefined;
  /** Video: a frame of the clip, repeated along its picture strip. */
  thumb?: string | undefined;
};

export type TimelineTransitionData = {
  id: string;
  /** The cut the transition sits on, in frames. */
  at: number;
  duration: number;
  /** Accessible name, e.g. "Dissolve, 12 frames". */
  label: string;
  /** The branch whose agent added it. */
  hue?: Hue | undefined;
};

/** Reads a pointer's frame on a lane, in either writing direction. */
function frameAt(event: PointerEvent<HTMLElement>, scale: TimeScale): number {
  const rect = event.currentTarget.getBoundingClientRect();
  const rtl = event.currentTarget.matches(":dir(rtl)");
  return pxToFrames(rtl ? rect.right - event.clientX : event.clientX - rect.left, scale);
}

export type TimelineRulerProps = Omit<HTMLAttributes<HTMLDivElement>, "children"> & {
  /** The last frame to draw. */
  duration: number;
  scale: TimeScale;
  /** Called while the pointer is pressed or dragged along the ruler. */
  onSeek?: ((frame: number) => void) | undefined;
};

/** The room a tick's timecode takes: eleven mono characters and the gap before them. */
const TICK_LABEL_PX = 80;

/**
 * The time ruler: a timecode at each major tick, short marks between. A tick
 * too near the end to fit its timecode goes without one.
 */
export function TimelineRuler({ duration, scale, onSeek, className, style, ...rest }: TimelineRulerProps) {
  const ticks = rulerTicks(0, duration, scale, 96, TICK_LABEL_PX);
  const seek = (event: PointerEvent<HTMLDivElement>) => onSeek?.(Math.min(duration, frameAt(event, scale)));
  return (
    <div
      aria-hidden="true"
      className={cn(
        "relative h-(--ruler-h) shrink-0 overflow-hidden select-none",
        onSeek !== undefined && "cursor-ew-resize touch-none pointer-coarse:h-10",
        className,
      )}
      style={{ width: framesToPx(duration, scale), ...style }}
      onPointerDown={(event) => {
        if (onSeek === undefined) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        seek(event);
      }}
      onPointerMove={(event) => {
        if (event.currentTarget.hasPointerCapture(event.pointerId)) seek(event);
      }}
      {...rest}
    >
      {ticks.map((tick) => (
        <span
          key={tick.frame}
          className={cn("absolute bottom-0 w-px", tick.major ? "h-full bg-line" : "h-1.5 bg-line-soft")}
          style={{ insetInlineStart: tick.x }}
        >
          {tick.labelled ? (
            <span dir="ltr" className="type-code absolute start-1.5 top-0.5 text-[0.625rem] whitespace-nowrap text-ink-faint">
              {framesToTimecode(tick.frame, scale.fps)}
            </span>
          ) : null}
        </span>
      ))}
    </div>
  );
}

export type TimelineClipProps = Omit<HTMLAttributes<HTMLElement>, "children" | "onSelect"> & {
  clip: TimelineClipData;
  kind: TrackKind;
  box: ClipBox;
  fps: number;
  /** Accessible name; defaults to the clip's name and length. */
  label?: string | undefined;
  /** Makes the clip a button. */
  onSelect?: ((id: string) => void) | undefined;
};

/**
 * A clip on a track. A clip an agent touched carries its branch's hue; the
 * person's own cut stays neutral, and the selection is amber. Under the pointer
 * its edge brightens; keyboard focus is a white ring, apart from the selection.
 * A clip too narrow for both drops its length and keeps its name.
 */
export function TimelineClip({ clip, kind, box, fps, label, onSelect, className, style, ...rest }: TimelineClipProps) {
  const length = framesToShortTimecode(clip.duration, fps);
  const touched = clip.hue !== undefined;
  const place: CSSProperties = {
    insetInlineStart: box.x,
    width: box.width,
    ...(clip.hue === undefined ? {} : hueStyle(clip.hue)),
    ...style,
  };
  const classes = cn(
    "@container absolute inset-y-1 flex flex-col overflow-hidden rounded-[0.1875rem] border text-start text-ink",
    touched
      ? "border-(color:--hue)/70 bg-[color-mix(in_oklch,var(--hue)_16%,var(--color-room-800))]"
      : cn("border-line-strong/70", KIND_FILL[kind]),
    onSelect !== undefined && (touched ? "hover:border-(color:--hue)" : "hover:border-ink-muted"),
    clip.selected === true && "z-[1] ring-2 ring-master ring-inset",
    className,
  );
  const body = (
    <>
      {touched ? <span aria-hidden="true" className="absolute inset-y-0 start-0 w-[3px] bg-(--hue)" /> : null}
      <span className={cn("flex min-w-0 items-center gap-2 px-2", kind === "caption" ? "h-full" : "h-5 shrink-0")}>
        <span className="type-label truncate">{clip.name}</span>
        {kind !== "caption" ? (
          <span dir="ltr" className="type-code ms-auto shrink-0 text-[0.625rem] text-ink-muted @max-[5.5rem]:hidden">
            {length}
          </span>
        ) : null}
      </span>
      {kind === "video" ? (
        <span
          aria-hidden="true"
          className="mx-px mb-px min-h-0 flex-1 bg-screen/70 bg-[length:auto_100%] bg-repeat-x"
          style={clip.thumb === undefined ? undefined : { backgroundImage: `url(${JSON.stringify(clip.thumb)})` }}
        />
      ) : null}
      {kind === "audio" && clip.peaks !== undefined ? (
        <Waveform
          peaks={clip.peaks}
          className={cn("h-auto min-h-0 flex-1 px-px", touched ? "text-(color:--hue)" : "text-ink-faint")}
        />
      ) : null}
    </>
  );
  const name = label ?? `${clip.name}, ${length}`;
  if (onSelect !== undefined) {
    return (
      <button
        type="button"
        aria-label={name}
        aria-pressed={clip.selected === true}
        className={cn(classes, "transition-colors duration-quick focus-visible:z-[2] focus-visible:rounded-[0.1875rem]", FOCUS_INK)}
        style={place}
        data-clip={clip.id}
        onClick={() => onSelect(clip.id)}
        {...rest}
      >
        {body}
      </button>
    );
  }
  return (
    <div role="img" aria-label={name} className={classes} style={place} data-clip={clip.id} {...rest}>
      {body}
    </div>
  );
}

export type TimelineTransitionProps = Omit<HTMLAttributes<HTMLSpanElement>, "children"> & {
  transition: TimelineTransitionData;
  scale: TimeScale;
};

/** A transition at a cut: a box across both clips, under their names, with the classic diagonal. */
export function TimelineTransition({ transition, scale, className, style, ...rest }: TimelineTransitionProps) {
  const box = transitionBox(transition.at, transition.duration, scale);
  return (
    <span
      role="img"
      aria-label={transition.label}
      className={cn(
        "pointer-events-none absolute top-6 bottom-1 z-[1] rounded-[0.125rem] border bg-room-950/60",
        transition.hue === undefined ? "border-ink/50 text-ink/70" : "border-(color:--hue) text-(color:--hue)",
        className,
      )}
      style={{
        insetInlineStart: box.x,
        width: box.width,
        ...(transition.hue === undefined ? {} : hueStyle(transition.hue)),
        ...style,
      }}
      {...rest}
    >
      <svg viewBox="0 0 10 10" preserveAspectRatio="none" className="size-full" aria-hidden="true">
        <path d="M0 10 10 0" fill="none" stroke="currentColor" strokeWidth="1" vectorEffect="non-scaling-stroke" />
      </svg>
    </span>
  );
}

export type PlayheadProps = Omit<HTMLAttributes<HTMLDivElement>, "children"> & {
  /** The playhead's position, in frames. */
  frame: number;
  duration: number;
  scale: TimeScale;
  /** Names the playhead for screen readers. Needed when `onSeek` is set. */
  label?: string | undefined;
  /**
   * Makes the playhead a slider: an arrow moves a frame, with Shift a second,
   * the page keys five seconds, Home and End the ends.
   */
  onSeek?: ((frame: number) => void) | undefined;
};

/**
 * The playhead: the amber line that marks where the person is. The pointer
 * passes through it to the ruler underneath, so dragging its head drags the
 * ruler; the keyboard reaches it as a slider.
 */
export function Playhead({ frame, duration, scale, label, onSeek, className, style, ...rest }: PlayheadProps) {
  const interactive = onSeek !== undefined;
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    const next = seekByKey(event.key, {
      frame,
      duration,
      fps: scale.fps,
      shift: event.shiftKey,
      rtl: event.currentTarget.matches(":dir(rtl)"),
    });
    if (next === undefined) return;
    event.preventDefault();
    onSeek?.(next);
  };
  return (
    <div
      className={cn(
        "pointer-events-none absolute inset-y-0 z-[4] w-px bg-playhead [translate:var(--playhead-x)] rtl:[translate:calc(var(--playhead-x)*-1)]",
        className,
      )}
      style={{ "--playhead-x": `${framesToPx(frame, scale)}px`, ...style } as CSSProperties}
      {...rest}
    >
      {/* The head's shape is drawn by the inner span: a clip-path on the slider itself would cut its focus ring away. */}
      <div
        className={cn("absolute -start-[5px] top-0 h-3.5 w-[11px] focus-visible:rounded-[0.125rem] focus-visible:outline-offset-2", FOCUS_INK)}
        {...(interactive
          ? {
              role: "slider",
              tabIndex: 0,
              "aria-label": label,
              "aria-orientation": "horizontal" as const,
              "aria-valuemin": 0,
              "aria-valuemax": duration,
              "aria-valuenow": frame,
              "aria-valuetext": framesToTimecode(frame, scale.fps),
              onKeyDown,
            }
          : { "aria-hidden": true })}
      >
        <span aria-hidden="true" className="block size-full bg-playhead [clip-path:polygon(0_0,100%_0,100%_55%,50%_100%,0_55%)]" />
      </div>
    </div>
  );
}
