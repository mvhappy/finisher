import { Tooltip as Base } from "@base-ui/react/tooltip";
import type { ReactElement, ReactNode } from "react";
import { cn } from "../lib/cn.ts";
import { POSITIONER } from "../lib/styles.ts";

export type TooltipProviderProps = Base.Provider.Props;

/** Shares one delay between neighbouring tooltips, so moving along a toolbar shows each at once. */
export function TooltipProvider(props: TooltipProviderProps) {
  return <Base.Provider {...props} />;
}

export type TooltipProps = {
  /** What the tooltip says. */
  content: ReactNode;
  /** The element the tooltip describes. It must take a ref and spread its props. */
  children: ReactElement<Record<string, unknown>>;
  side?: Base.Positioner.Props["side"] | undefined;
  align?: Base.Positioner.Props["align"] | undefined;
  sideOffset?: number | undefined;
  open?: boolean | undefined;
  defaultOpen?: boolean | undefined;
  onOpenChange?: Base.Root.Props["onOpenChange"] | undefined;
  disabled?: boolean | undefined;
  className?: string | undefined;
};

/** A short label for a control, shown on hover and on keyboard focus. It cuts in and out. */
export function Tooltip({
  content,
  children,
  side = "top",
  align = "center",
  sideOffset = 6,
  open,
  defaultOpen,
  onOpenChange,
  disabled,
  className,
}: TooltipProps) {
  return (
    <Base.Root
      {...(open !== undefined ? { open } : {})}
      {...(defaultOpen !== undefined ? { defaultOpen } : {})}
      {...(onOpenChange !== undefined ? { onOpenChange } : {})}
      {...(disabled !== undefined ? { disabled } : {})}
    >
      <Base.Trigger render={children} />
      <Base.Portal>
        <Base.Positioner className={POSITIONER} side={side} align={align} sideOffset={sideOffset} collisionPadding={8}>
          <Base.Popup
            className={cn(
              "type-label flex items-center gap-2 rounded-control border border-line-strong bg-room-700 px-2 py-1 text-ink shadow-panel",
              className,
            )}
          >
            {content}
          </Base.Popup>
        </Base.Positioner>
      </Base.Portal>
    </Base.Root>
  );
}
