import type { HTMLAttributes, ReactNode } from "react";
import { cn } from "../lib/cn.ts";
import { hueStyle, type Hue } from "../lib/hue.ts";
import { useFocusOnSettle } from "../lib/useFocusOnSettle.ts";
import { Badge } from "./Badge.tsx";
import { Button } from "./Button.tsx";
import { Icon } from "./Icon.tsx";

export type TransactionState = "pending" | "accepted" | "rejected";

export type TransactionOp = {
  id: string;
  /** The op's stable code, e.g. `item.trim`. */
  op: string;
  /** What the op does to the timeline, in the reader's words. */
  summary: ReactNode;
};

export type TransactionCardProps = Omit<HTMLAttributes<HTMLElement>, "title"> & {
  /** What the agent proposes, as one sentence. */
  title: ReactNode;
  /** The branch the change is on. */
  branch?: string | undefined;
  /** The branch's hue. Defaults to cyan. */
  hue?: Hue | undefined;
  state?: TransactionState | undefined;
  /** The state in words: "Waiting for you", "Accepted", "Rejected". */
  stateLabel: string;
  ops: readonly TransactionOp[];
  /** Shown beside the branch: a transaction id, a time. */
  meta?: ReactNode;
  acceptLabel?: string | undefined;
  rejectLabel?: string | undefined;
  onAccept?: (() => void) | undefined;
  onReject?: (() => void) | undefined;
};

/**
 * One change an agent proposes: the ops it is made of, and the person's
 * decision. Accept is the amber action; once decided, the card keeps the
 * record, drops the buttons and takes the focus they held.
 */
export function TransactionCard({
  title,
  branch,
  hue = "cyan",
  state = "pending",
  stateLabel,
  ops,
  meta,
  acceptLabel,
  rejectLabel,
  onAccept,
  onReject,
  className,
  style,
  children,
  ...rest
}: TransactionCardProps) {
  const pending = state === "pending";
  const card = useFocusOnSettle<HTMLElement>(!pending);
  return (
    <article
      ref={card}
      tabIndex={-1}
      className={cn(
        "relative overflow-hidden rounded-panel border border-line bg-room-850 ps-[3px] focus-visible:rounded-panel",
        pending && "shadow-panel",
        className,
      )}
      style={{ ...hueStyle(hue), ...style }}
      data-state={state}
      {...rest}
    >
      <span aria-hidden="true" className={cn("absolute inset-y-0 start-0 w-[3px] bg-(--hue)", !pending && "opacity-50")} />
      <header className="flex flex-wrap items-start gap-x-3 gap-y-2 p-3 pb-2">
        <div className="min-w-0 flex-1">
          <h3 className="type-ui text-ink">{title}</h3>
          {branch !== undefined || (meta !== undefined && meta !== null) ? (
            <p className="type-code mt-1 flex flex-wrap gap-x-2 text-[0.6875rem] text-ink-muted">
              {branch !== undefined ? (
                <span dir="ltr" className="text-(color:--hue)">
                  {branch}
                </span>
              ) : null}
              {meta !== undefined && meta !== null ? <bdi>{meta}</bdi> : null}
            </p>
          ) : null}
        </div>
        <Badge tone={state === "accepted" ? "green" : state === "rejected" ? "red" : "master"} dot={pending}>
          {state === "accepted" ? <Icon name="check" className="size-3.5" /> : null}
          {state === "rejected" ? <Icon name="close" className="size-3.5" /> : null}
          {stateLabel}
        </Badge>
      </header>
      <ol className="grid gap-px px-3 pb-3">
        {ops.map((op) => (
          <li key={op.id} className="grid grid-cols-[6.5rem_minmax(0,1fr)] items-baseline gap-2 py-1">
            <code dir="ltr" className="type-code truncate text-[0.6875rem] text-ink-muted rtl:text-right">
              {op.op}
            </code>
            <span className={cn("text-sm", state === "rejected" ? "text-ink-muted line-through" : "text-ink")}>
              {op.summary}
            </span>
          </li>
        ))}
      </ol>
      {children}
      {pending && (acceptLabel !== undefined || rejectLabel !== undefined) ? (
        <footer className="flex flex-wrap justify-end gap-2 border-t border-line-soft p-3">
          {rejectLabel !== undefined ? (
            <Button variant="ghost" size="sm" onClick={onReject}>
              {rejectLabel}
            </Button>
          ) : null}
          {acceptLabel !== undefined ? (
            <Button size="sm" onClick={onAccept}>
              {acceptLabel}
            </Button>
          ) : null}
        </footer>
      ) : null}
    </article>
  );
}
