import type { CSSProperties, HTMLAttributes } from "react";
import { cn } from "../lib/cn.ts";
import type { IconName } from "../lib/icons.ts";
import { framesToPx, layoutClips, timelineEnd, type TimeScale } from "../lib/timeline.ts";
import { Icon } from "./Icon.tsx";
import {
  Playhead,
  TimelineClip,
  TimelineRuler,
  TimelineTransition,
  type TimelineClipData,
  type TimelineTransitionData,
  type TrackKind,
} from "./TimelineParts.tsx";

export type TimelineTrackData = {
  id: string;
  kind: TrackKind;
  /** The short name in the track's head: V1, A1, C1. */
  name: string;
  clips: readonly TimelineClipData[];
  transitions?: readonly TimelineTransitionData[] | undefined;
  locked?: boolean | undefined;
  muted?: boolean | undefined;
};

export type TimelineLabels = {
  /** Names the playhead slider. */
  playhead: string;
  /** Read after a locked track's name. */
  locked?: string | undefined;
  /** Read after a muted track's name. */
  muted?: string | undefined;
};

export type TimelineProps = Omit<HTMLAttributes<HTMLDivElement>, "children"> & {
  /** Names the timeline for screen readers. */
  label: string;
  labels: TimelineLabels;
  tracks: readonly TimelineTrackData[];
  fps?: number | undefined;
  /** The zoom: how many pixels one second takes. */
  pxPerSecond?: number | undefined;
  /** The playhead's position in frames. Leave out to draw none. */
  playhead?: number | undefined;
  /** The length to draw, in frames. Defaults to the last clip's end plus two seconds. */
  duration?: number | undefined;
  /** Called with a frame when the person drags the ruler or moves the playhead. */
  onSeek?: ((frame: number) => void) | undefined;
  /** Called with a clip id when a clip is chosen. Without it clips are not buttons. */
  onSelectClip?: ((id: string) => void) | undefined;
  /** Accessible name for a clip; defaults to its name and length. */
  clipLabel?: ((clip: TimelineClipData, track: TimelineTrackData) => string) | undefined;
};

const KIND_ICON: Record<TrackKind, IconName> = { video: "video", audio: "audio", caption: "caption" };

const KIND_HEIGHT: Record<TrackKind, string> = {
  video: "h-(--track-video-h)",
  audio: "h-(--track-audio-h)",
  // A caption is a button too: under a finger its track is tall enough to press.
  caption: "h-(--track-caption-h) pointer-coarse:h-12",
};

const HEAD = "sticky start-0 z-[5] flex w-(--track-head-w) shrink-0 items-center gap-1 border-e border-line bg-room-900 px-1.5";

/** Room before frame 0, so the playhead's head is whole at the start instead of half under the track names. */
const LEAD = "ms-1.5";
const LEAD_REM = 0.375;

/**
 * The timeline: a ruler, tracks of clips with transitions at their cuts, and
 * the playhead. It scrolls sideways; the track names stay in place. The
 * keyboard reaches the playhead first, then the clips in track order.
 */
export function Timeline({
  label,
  labels,
  tracks,
  fps = 24,
  pxPerSecond = 48,
  playhead,
  duration,
  onSeek,
  onSelectClip,
  clipLabel,
  className,
  ...rest
}: TimelineProps) {
  const scale: TimeScale = { fps, pxPerSecond };
  const frames = duration ?? timelineEnd(tracks) + fps * 2;
  const laneWidth = framesToPx(frames, scale);
  const lane: CSSProperties = { width: laneWidth };
  return (
    <div className={cn("overflow-hidden rounded-panel border border-line bg-room-950", className)} {...rest}>
      <div
        role="group"
        aria-label={label}
        className="overflow-x-auto overscroll-x-contain focus-visible:-outline-offset-2"
        tabIndex={onSelectClip === undefined && onSeek === undefined ? 0 : undefined}
      >
        <div className="relative min-w-full" style={{ width: `calc(var(--track-head-w) + ${laneWidth}px + ${LEAD_REM * 2}rem)` }}>
          <div className="flex border-b border-line bg-room-900">
            <div className={HEAD} />
            <TimelineRuler className={LEAD} duration={frames} scale={scale} onSeek={onSeek} />
          </div>
          {playhead !== undefined ? (
            <Playhead
              className="start-[calc(var(--track-head-w)+0.375rem)]"
              frame={Math.min(frames, Math.max(0, playhead))}
              duration={frames}
              scale={scale}
              label={labels.playhead}
              onSeek={onSeek}
            />
          ) : null}
          {tracks.map((track, index) => (
            <div
              key={track.id}
              role="group"
              aria-label={[track.name, track.locked === true ? labels.locked : undefined, track.muted === true ? labels.muted : undefined]
                .filter((part) => part !== undefined)
                .join(", ")}
              className={cn("flex", index > 0 && "border-t border-line-soft")}
            >
              <div className={cn(HEAD, "text-ink-muted")}>
                <Icon name={KIND_ICON[track.kind]} className="size-4" />
                <span className="type-code min-w-0 truncate text-[0.6875rem]">{track.name}</span>
                {track.locked === true || track.muted === true ? (
                  <span className="ms-auto grid shrink-0 gap-px">
                    {track.locked === true ? <Icon name="lock" className="size-3.5" /> : null}
                    {track.muted === true ? <Icon name="mute" className="size-3.5" /> : null}
                  </span>
                ) : null}
              </div>
              <div
                className={cn("relative shrink-0", LEAD, KIND_HEIGHT[track.kind], (track.locked === true || track.muted === true) && "opacity-60")}
                style={lane}
              >
                {layoutClips(track.clips, scale).map(({ clip, x, width }) => (
                  <TimelineClip
                    key={clip.id}
                    clip={clip}
                    kind={track.kind}
                    box={{ x, width }}
                    fps={fps}
                    label={clipLabel?.(clip, track)}
                    onSelect={track.locked === true ? undefined : onSelectClip}
                  />
                ))}
                {track.transitions?.map((transition) => (
                  <TimelineTransition key={transition.id} transition={transition} scale={scale} />
                ))}
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
