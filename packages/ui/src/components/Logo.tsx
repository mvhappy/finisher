import type { SVGAttributes } from "react";
import { cn, withDefaultSize } from "../lib/cn.ts";

export type MarkProps = Omit<SVGAttributes<SVGSVGElement>, "children"> & {
  /** Accessible name. Leave out when the mark sits beside the written name. */
  title?: string | undefined;
};

/**
 * The Finisher mark: an F drawn as a timeline. The stem is the playhead, the
 * two arms are clips on two tracks, the lower one cut shorter.
 */
export function Mark({ title, className, ...rest }: MarkProps) {
  return (
    <svg
      viewBox="0 0 32 32"
      className={withDefaultSize("size-6", className)}
      role={title === undefined ? "presentation" : "img"}
      aria-hidden={title === undefined ? true : undefined}
      aria-label={title}
      {...rest}
    >
      <path d="M5 3h8l-2.6 4.2V29H7.6V7.2L5 3Z" fill="var(--color-master)" />
      <rect x="13" y="6.5" width="15" height="6.5" rx="1.25" fill="currentColor" />
      <rect x="13" y="16" width="9.5" height="6.5" rx="1.25" fill="currentColor" opacity="0.62" />
    </svg>
  );
}

export type WordmarkProps = {
  className?: string | undefined;
  /** Hides the written name visually but keeps it for screen readers. */
  markOnly?: boolean | undefined;
};

/** The mark with the name set in the wide cut of Archivo. */
export function Wordmark({ className, markOnly = false }: WordmarkProps) {
  return (
    <span className={cn("inline-flex items-center gap-2 text-ink", className)}>
      <Mark />
      <span
        className={cn("text-[1.0625rem] leading-none font-[680] tracking-[-0.03em]", markOnly && "sr-only")}
        style={{ fontVariationSettings: '"wdth" 122' }}
      >
        Finisher
      </span>
    </span>
  );
}
