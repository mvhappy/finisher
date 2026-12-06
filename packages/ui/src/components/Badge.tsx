import type { HTMLAttributes, ReactNode } from "react";
import { cn } from "../lib/cn.ts";
import { hueStyle, type Hue } from "../lib/hue.ts";

export type BadgeTone = "neutral" | "outline" | Hue;

export type BadgeProps = Omit<HTMLAttributes<HTMLSpanElement>, "children"> & {
  tone?: BadgeTone | undefined;
  /** Shows a filled dot before the text. */
  dot?: boolean | undefined;
  children?: ReactNode;
};

/** A short status or category label. */
export function Badge({ tone = "neutral", dot = false, className, style, children, ...rest }: BadgeProps) {
  const hued = tone !== "neutral" && tone !== "outline";
  return (
    <span
      className={cn(
        "type-label inline-flex h-6 items-center gap-1.5 rounded-full px-2.5",
        tone === "neutral" && "bg-room-700 text-ink-muted",
        tone === "outline" && "border border-line-strong text-ink-muted",
        hued && "bg-[color-mix(in_oklch,var(--hue)_14%,transparent)] text-(color:--hue)",
        className,
      )}
      style={hued ? { ...hueStyle(tone), ...style } : style}
      {...rest}
    >
      {dot ? <span aria-hidden="true" className="size-1.5 rounded-full bg-current" /> : null}
      {children}
    </span>
  );
}
