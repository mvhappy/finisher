import { Popover as Base } from "@base-ui/react/popover";
import { cn } from "../lib/cn.ts";
import { POPUP, POSITIONER, type WithClassName } from "../lib/styles.ts";

export type PopoverProps = Base.Root.Props;

/** A small floating panel anchored to its trigger. */
export function Popover(props: PopoverProps) {
  return <Base.Root {...props} />;
}

export type PopoverTriggerProps = WithClassName<Base.Trigger.Props>;

export function PopoverTrigger(props: PopoverTriggerProps) {
  return <Base.Trigger {...props} />;
}

export type PopoverContentProps = WithClassName<Base.Popup.Props> & {
  side?: Base.Positioner.Props["side"] | undefined;
  align?: Base.Positioner.Props["align"] | undefined;
  sideOffset?: number | undefined;
};

/** The panel. It wipes open from the edge nearest its trigger. */
export function PopoverContent({ className, side = "bottom", align = "center", sideOffset = 8, ...rest }: PopoverContentProps) {
  return (
    <Base.Portal>
      <Base.Positioner className={POSITIONER} side={side} align={align} sideOffset={sideOffset} collisionPadding={8}>
        <Base.Popup className={cn(POPUP, "grid w-72 max-w-[calc(100vw-1rem)] gap-2 p-4", className)} {...rest} />
      </Base.Positioner>
    </Base.Portal>
  );
}

export type PopoverTitleProps = WithClassName<Base.Title.Props>;

export function PopoverTitle({ className, ...rest }: PopoverTitleProps) {
  return <Base.Title className={cn("type-ui text-ink", className)} {...rest} />;
}

export type PopoverDescriptionProps = WithClassName<Base.Description.Props>;

export function PopoverDescription({ className, ...rest }: PopoverDescriptionProps) {
  return <Base.Description className={cn("text-sm text-ink-muted", className)} {...rest} />;
}

export type PopoverCloseProps = WithClassName<Base.Close.Props>;

export function PopoverClose(props: PopoverCloseProps) {
  return <Base.Close {...props} />;
}
