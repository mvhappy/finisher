import type { HTMLAttributes, ReactNode } from "react";
import { cn } from "../lib/cn.ts";
import { framesToTimecode } from "../lib/timecode.ts";
import { Screen, type ScreenProps } from "./Screen.tsx";
import { Toolbar, ToolbarButton, ToolbarSeparator } from "./Toolbar.tsx";

export type ViewerLabels = {
  /** Names the transport controls as a group. */
  transport: string;
  play: string;
  pause: string;
  stepBack: string;
  stepForward: string;
  toStart: string;
  toEnd: string;
  safeZones: string;
};

export type ViewerProps = Omit<HTMLAttributes<HTMLDivElement>, "children" | "title"> & {
  labels: ViewerLabels;
  /** What is on screen: the timeline's or the branch's name. */
  title?: ReactNode;
  /** Shown at the end of the title row: format, zoom. */
  detail?: ReactNode;
  /** The playhead's position, in frames. */
  frame: number;
  /** The timeline's length, in frames. */
  duration: number;
  fps?: number | undefined;
  playing?: boolean | undefined;
  safeZones?: boolean | undefined;
  /** Called to start or stop playback. */
  onPlayingChange?: ((playing: boolean) => void) | undefined;
  /** Called with the frame to go to. */
  onSeek?: ((frame: number) => void) | undefined;
  onSafeZonesChange?: ((on: boolean) => void) | undefined;
  /** The picture: passed to `Screen`. */
  screen?: Omit<ScreenProps, "safeZones" | "children"> | undefined;
  /** Overlays drawn above the picture: captions, handles. */
  children?: ReactNode;
  /** More tools at the end of the transport bar. */
  tools?: ReactNode;
};

/**
 * The viewer: the picture on its true black, with the timecode, the transport
 * and the safe-zone toggle under it.
 */
export function Viewer({
  labels,
  title,
  detail,
  frame,
  duration,
  fps = 24,
  playing = false,
  safeZones = false,
  onPlayingChange,
  onSeek,
  onSafeZonesChange,
  screen,
  children,
  tools,
  className,
  ...rest
}: ViewerProps) {
  const go = (to: number) => onSeek?.(Math.min(duration, Math.max(0, to)));
  const hasTitle = (title !== undefined && title !== null) || (detail !== undefined && detail !== null);
  return (
    <div className={cn("flex min-w-0 flex-col bg-room-950", className)} {...rest}>
      {hasTitle ? (
        <div className="flex h-9 shrink-0 items-center gap-3 px-3">
          <div className="type-ui min-w-0 truncate text-ink-muted">{title}</div>
          <div className="type-code ms-auto shrink-0 text-[0.6875rem] text-ink-faint">{detail}</div>
        </div>
      ) : null}
      <div className="grid min-h-0 flex-1 place-items-center px-3 pb-3 @container">
        <Screen {...screen} safeZones={safeZones} className={cn("w-full", screen?.className)}>
          {children}
        </Screen>
      </div>
      <div className="grid shrink-0 grid-cols-[1fr_auto_1fr] items-center gap-2 border-t border-line-soft bg-room-900 px-2 py-1">
        <div className="type-code flex min-w-0 items-baseline gap-2 ps-1">
          <span dir="ltr" className="text-ink">
            {framesToTimecode(frame, fps)}
          </span>
          <span dir="ltr" className="hidden text-[0.6875rem] text-ink-faint sm:inline">
            {framesToTimecode(duration, fps)}
          </span>
        </div>
        <Toolbar aria-label={labels.transport}>
          <ToolbarButton icon="skip-back" label={labels.toStart} size="sm" className="max-xs:hidden" onClick={() => go(0)} />
          <ToolbarButton icon="step-back" label={labels.stepBack} size="sm" onClick={() => go(frame - 1)} />
          <ToolbarButton
            icon={playing ? "pause" : "play"}
            label={playing ? labels.pause : labels.play}
            variant="primary"
            onClick={() => onPlayingChange?.(!playing)}
          />
          <ToolbarButton icon="step-forward" label={labels.stepForward} size="sm" onClick={() => go(frame + 1)} />
          <ToolbarButton icon="skip-forward" label={labels.toEnd} size="sm" className="max-xs:hidden" onClick={() => go(duration)} />
        </Toolbar>
        <Toolbar aria-label={labels.safeZones} className="justify-self-end">
          {tools}
          {tools !== undefined && tools !== null ? <ToolbarSeparator orientation="vertical" /> : null}
          <ToolbarButton
            icon="safe-zones"
            label={labels.safeZones}
            size="sm"
            pressed={safeZones}
            onClick={() => onSafeZonesChange?.(!safeZones)}
          />
        </Toolbar>
      </div>
    </div>
  );
}
