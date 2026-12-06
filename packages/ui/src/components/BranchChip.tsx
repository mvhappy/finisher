import type { HTMLAttributes } from "react";
import { cn } from "../lib/cn.ts";
import { hueForBranch, hueStyle, type Hue } from "../lib/hue.ts";
import { WorkingDot } from "./WorkingDot.tsx";

export type BranchStatus = "working" | "review" | "merged" | "idle";

export type BranchChipProps = Omit<HTMLAttributes<HTMLSpanElement>, "children"> & {
  name: string;
  /** Defaults to a hue derived from the name; pass `master` for the main branch. */
  hue?: Hue | undefined;
  status?: BranchStatus | undefined;
  /** Text read by screen readers for the status, e.g. "ready for review". */
  statusLabel?: string | undefined;
  selected?: boolean | undefined;
};

/**
 * A branch in the branch bar: its colour, its name, and what its agent is
 * doing. The dot fills with a wipe while the agent works, wears a ring when
 * the branch is ready for review, and is square once merged.
 */
export function BranchChip({
  name,
  hue,
  status = "idle",
  statusLabel,
  selected = false,
  className,
  style,
  ...rest
}: BranchChipProps) {
  const resolved = hue ?? hueForBranch(name);
  return (
    <span
      className={cn(
        "type-code inline-flex h-7 items-center gap-2 rounded-full border px-2.5 text-xs",
        selected
          ? "border-(color:--hue) bg-[color-mix(in_oklch,var(--hue)_12%,transparent)] text-ink"
          : "border-line bg-room-850 text-ink-muted",
        className,
      )}
      style={{ ...hueStyle(resolved), ...style }}
      {...rest}
    >
      {status === "working" ? (
        <WorkingDot aria-hidden="true" />
      ) : (
        <span
          aria-hidden="true"
          className={cn(
            "size-2 shrink-0 bg-(--hue)",
            status === "merged" ? "rounded-[1px]" : "rounded-full",
            status === "review" && "ring-2 ring-(color:--hue)/30",
          )}
        />
      )}
      <span dir="ltr">{name}</span>
      {statusLabel ? <span className="sr-only">, {statusLabel}</span> : null}
    </span>
  );
}
