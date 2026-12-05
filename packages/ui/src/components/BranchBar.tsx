import type { HTMLAttributes, ReactNode } from "react";
import { cn } from "../lib/cn.ts";
import type { Hue } from "../lib/hue.ts";
import { FOCUS_INK, TOUCH_AREA } from "../lib/styles.ts";
import { BranchChip, type BranchStatus } from "./BranchChip.tsx";

export type BranchChanges = { added?: number | undefined; changed?: number | undefined; removed?: number | undefined };

export type BranchBarItem = {
  name: string;
  /** Defaults to a hue derived from the name; pass `master` for the main branch. */
  hue?: Hue | undefined;
  status?: BranchStatus | undefined;
  /** The status in words, for screen readers. */
  statusLabel?: string | undefined;
  /** How the branch differs from the main one. */
  changes?: BranchChanges | undefined;
  /** The change counts in words, for screen readers, e.g. "3 added, 2 changed". */
  changesLabel?: string | undefined;
};

export type BranchBarProps = Omit<HTMLAttributes<HTMLDivElement>, "children" | "onSelect"> & {
  /** Names the bar for screen readers. */
  label: string;
  branches: readonly BranchBarItem[];
  /** The name of the branch being viewed. */
  current?: string | undefined;
  /** Called with a branch name when its chip is chosen. Without it the chips are not buttons. */
  onSelect?: ((name: string) => void) | undefined;
  /** Controls at the end of the bar: compare, merge. */
  children?: ReactNode;
};

function Counts({ changes, label }: { changes: BranchChanges; label: string | undefined }) {
  const parts = [
    changes.added ? `+${changes.added}` : undefined,
    changes.changed ? `~${changes.changed}` : undefined,
    changes.removed ? `−${changes.removed}` : undefined,
  ].filter((part) => part !== undefined);
  if (parts.length === 0) return null;
  return (
    <span dir="ltr" className="type-code flex gap-1.5 pe-2.5 text-[0.6875rem] text-ink-muted rtl:ps-2.5 rtl:pe-0">
      {parts.map((part) => (
        <span key={part} aria-hidden={label === undefined ? undefined : true}>
          {part}
        </span>
      ))}
      {label !== undefined ? <span className="sr-only">{label}</span> : null}
    </span>
  );
}

/** The branches of a project: which one is on screen, what each agent is doing, and how far each has moved. */
export function BranchBar({ label, branches, current, onSelect, className, children, ...rest }: BranchBarProps) {
  return (
    <div
      role="group"
      aria-label={label}
      className={cn("relative flex min-h-11 items-center gap-2 overflow-x-auto px-2 py-1.5", className)}
      {...rest}
    >
      <ul className="flex items-center gap-1.5">
        {branches.map((branch) => {
          const selected = branch.name === current;
          const body = (
            <>
              <BranchChip
                name={branch.name}
                hue={branch.hue}
                status={branch.status}
                statusLabel={branch.statusLabel}
                selected={selected}
                className={
                  onSelect !== undefined && !selected
                    ? "transition-colors duration-quick group-hover/branch:border-line-strong group-hover/branch:text-ink"
                    : undefined
                }
              />
              {branch.changes !== undefined ? <Counts changes={branch.changes} label={branch.changesLabel} /> : null}
            </>
          );
          const shell = cn(
            "inline-flex items-center gap-2 rounded-full whitespace-nowrap",
            branch.changes !== undefined && "bg-room-950",
          );
          return (
            <li key={branch.name} className="flex">
              {onSelect !== undefined ? (
                <button
                  type="button"
                  aria-pressed={selected}
                  onClick={() => onSelect(branch.name)}
                  className={cn(shell, "group/branch transition-colors duration-quick ease-out hover:bg-room-700 focus-visible:rounded-full", FOCUS_INK, TOUCH_AREA)}
                >
                  {body}
                </button>
              ) : (
                <span className={shell} aria-current={selected ? "true" : undefined}>
                  {body}
                </span>
              )}
            </li>
          );
        })}
      </ul>
      {children !== undefined && children !== null ? <div className="ms-auto flex shrink-0 items-center gap-1">{children}</div> : null}
    </div>
  );
}
