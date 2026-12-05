import type { CSSProperties, HTMLAttributes, ReactNode } from "react";
import { cn } from "../lib/cn.ts";

export type ScreenAspect = "16:9" | "9:16" | "1:1" | "4:5" | "2.39:1" | "4:3";

const RATIO: Record<ScreenAspect, string> = {
  "16:9": "16 / 9",
  "9:16": "9 / 16",
  "1:1": "1 / 1",
  "4:5": "4 / 5",
  "2.39:1": "2.39 / 1",
  "4:3": "4 / 3",
};

export type ScreenProps = Omit<HTMLAttributes<HTMLDivElement>, "children"> & {
  aspect?: ScreenAspect | undefined;
  /** A still shown until the video plays, or instead of one. */
  poster?: string | undefined;
  /** The video file. Without it the screen shows its slate. */
  src?: string | undefined;
  /** What the slate says while there is no picture: the piece's title. */
  slate?: string | undefined;
  /** A second slate line: format, runtime, who cut it. */
  slateDetail?: string | undefined;
  /** Draws title-safe and action-safe guides. */
  safeZones?: boolean | undefined;
  /** Text alternative for the picture. */
  label?: string | undefined;
  /** Overlays drawn above the picture (captions, handles, badges). */
  children?: ReactNode;
};

/**
 * A picture area: the only true black on the page. Shows a video, a still, or a
 * slate that names what will play here.
 */
export function Screen({
  aspect = "16:9",
  poster,
  src,
  slate,
  slateDetail,
  safeZones = false,
  label,
  className,
  style,
  children,
  ...rest
}: ScreenProps) {
  const frame: CSSProperties = { aspectRatio: RATIO[aspect], ...style };
  const empty = src === undefined && poster === undefined;
  // A slate is a picture by its name; with none it is decoration.
  const name = label ?? slate;
  return (
    <div
      className={cn("relative isolate overflow-hidden rounded-screen bg-screen text-ink", className)}
      style={frame}
      data-screen={empty ? "slate" : "picture"}
      {...rest}
    >
      {src !== undefined ? (
        <video
          className="absolute inset-0 size-full object-cover"
          src={src}
          poster={poster}
          muted
          loop
          playsInline
          preload="none"
          aria-label={label}
        />
      ) : poster !== undefined ? (
        <img className="absolute inset-0 size-full object-cover" src={poster} alt={label ?? ""} loading="lazy" decoding="async" />
      ) : (
        <div className="absolute inset-0 grid place-items-center" role={name === undefined ? "presentation" : "img"} aria-label={name}>
          <div
            aria-hidden="true"
            className="absolute inset-0"
            style={{ background: "radial-gradient(120% 85% at 50% 115%, oklch(0.3 0.01 265 / 0.5), transparent 62%)" }}
          />
          {/* The clapstick: the striped bar that says a take belongs here. */}
          <div
            aria-hidden="true"
            className="absolute inset-x-0 top-0 h-[clamp(0.5rem,5.5%,1.125rem)] border-b border-ink/25"
            style={{
              background:
                "repeating-linear-gradient(-58deg, var(--color-ink) 0 0.75rem, transparent 0.75rem 1.5rem)",
              opacity: 0.88,
            }}
          />
          {slate !== undefined ? (
            <div className="relative px-4 text-center">
              <div className="type-subhead text-ink">{slate}</div>
              {slateDetail !== undefined ? <div className="type-code mt-1 text-ink-faint">{slateDetail}</div> : null}
            </div>
          ) : null}
        </div>
      )}
      {safeZones ? (
        <div aria-hidden="true" className="pointer-events-none absolute inset-0">
          <div className="absolute inset-[5%] border border-dashed border-ink/15" />
          <div className="absolute inset-[10%] border border-ink/10" />
        </div>
      ) : null}
      {children}
    </div>
  );
}
