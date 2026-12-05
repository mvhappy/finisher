import type { HTMLAttributes, ReactNode } from "react";
import { cn } from "../lib/cn.ts";
import { framesToTimecode } from "../lib/timecode.ts";

export type PanelProps = HTMLAttributes<HTMLDivElement> & {
  /** `raised` sits above the room, `sunken` below it, `flat` only draws the line. */
  level?: "raised" | "sunken" | "flat" | undefined;
};

/** A bordered surface for grouped interface content. */
export function Panel({ level = "raised", className, ...rest }: PanelProps) {
  return (
    <div
      className={cn(
        "rounded-panel border border-line",
        level === "raised" && "bg-room-850 shadow-panel",
        level === "sunken" && "bg-room-950",
        className,
      )}
      {...rest}
    />
  );
}

export type KbdProps = HTMLAttributes<HTMLElement> & { children?: ReactNode };

/** A keyboard key. */
export function Kbd({ className, ...rest }: KbdProps) {
  return (
    <kbd
      className={cn(
        "type-code inline-flex h-5 min-w-5 items-center justify-center rounded-[0.25rem] border border-line-strong",
        "border-b-2 bg-room-800 px-1 text-[0.6875rem] text-ink-muted",
        className,
      )}
      {...rest}
    />
  );
}

export type TimecodeProps = Omit<HTMLAttributes<HTMLElement>, "children"> & {
  frames: number;
  fps?: number | undefined;
};

/** A frame position printed as `HH:MM:SS:FF` in tabular figures. It reads left to right in every locale. */
export function Timecode({ frames, fps = 24, className, ...rest }: TimecodeProps) {
  return (
    <span dir="ltr" className={cn("type-code", className)} {...rest}>
      {framesToTimecode(frames, fps)}
    </span>
  );
}
