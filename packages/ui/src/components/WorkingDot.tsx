import type { HTMLAttributes } from "react";
import { cn } from "../lib/cn.ts";

export type WorkingDotProps = Omit<HTMLAttributes<HTMLSpanElement>, "children">;

/**
 * The sign that an agent is at work: a ring in the current `--hue` (the
 * agent's branch; neutral without one, never amber, which is the person's)
 * that fills with a wipe, cuts back to empty and fills again.
 * A wipe, not a fade: opacity is kept for pictures. With reduced motion it is
 * a filled dot. Name it for screen readers with `role="img"` and `aria-label`,
 * or leave it out of the tree with `aria-hidden`.
 */
export function WorkingDot({ className, ...rest }: WorkingDotProps) {
  return (
    <span
      className={cn("relative block size-2 shrink-0 rounded-full ring-1 ring-(color:--hue,var(--color-ink-muted)) ring-inset", className)}
      data-working=""
      {...rest}
    >
      <span
        aria-hidden="true"
        className="absolute inset-0 animate-wipe rounded-full bg-(--hue,var(--color-ink-muted)) [animation-duration:var(--duration-scene)] [animation-iteration-count:infinite] [animation-timing-function:var(--ease-in-out)]"
      />
    </span>
  );
}
