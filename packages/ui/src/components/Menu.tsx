import { Menu as Base } from "@base-ui/react/menu";
import type { ReactNode } from "react";
import { cn } from "../lib/cn.ts";
import { OPTION, POPUP, POSITIONER, type WithClassName } from "../lib/styles.ts";
import { Icon } from "./Icon.tsx";

export type MenuProps = Base.Root.Props;

/** A list of actions that opens from a trigger. */
export function Menu(props: MenuProps) {
  return <Base.Root {...props} />;
}

export type MenuTriggerProps = WithClassName<Base.Trigger.Props>;

export function MenuTrigger(props: MenuTriggerProps) {
  return <Base.Trigger {...props} />;
}

export type MenuContentProps = WithClassName<Base.Popup.Props> & {
  side?: Base.Positioner.Props["side"] | undefined;
  align?: Base.Positioner.Props["align"] | undefined;
  sideOffset?: number | undefined;
};

export function MenuContent({ className, side = "bottom", align = "start", sideOffset = 6, ...rest }: MenuContentProps) {
  return (
    <Base.Portal>
      <Base.Positioner className={POSITIONER} side={side} align={align} sideOffset={sideOffset} collisionPadding={8}>
        <Base.Popup className={cn(POPUP, "min-w-44 p-1", className)} {...rest} />
      </Base.Positioner>
    </Base.Portal>
  );
}

export type MenuItemProps = WithClassName<Base.Item.Props> & {
  /** A keyboard shortcut shown at the end of the row. */
  shortcut?: ReactNode;
  /** Marks an action that removes something. */
  danger?: boolean | undefined;
};

export function MenuItem({ className, children, shortcut, danger = false, ...rest }: MenuItemProps) {
  return (
    <Base.Item className={cn(OPTION, danger && "text-branch-red data-highlighted:text-branch-red", className)} {...rest}>
      {children}
      {shortcut !== undefined && shortcut !== null ? (
        <span className="type-code ms-auto ps-4 text-[0.6875rem] text-ink-muted">{shortcut}</span>
      ) : null}
    </Base.Item>
  );
}

export type MenuCheckboxItemProps = WithClassName<Base.CheckboxItem.Props>;

/** A row that turns a setting on or off; the menu stays open. */
export function MenuCheckboxItem({ className, children, ...rest }: MenuCheckboxItemProps) {
  return (
    <Base.CheckboxItem className={cn(OPTION, "ps-8", className)} {...rest}>
      <Base.CheckboxItemIndicator className="absolute start-2 text-master">
        <Icon name="check" className="size-4" />
      </Base.CheckboxItemIndicator>
      {children}
    </Base.CheckboxItem>
  );
}

export type MenuRadioGroupProps = WithClassName<Base.RadioGroup.Props>;

export function MenuRadioGroup(props: MenuRadioGroupProps) {
  return <Base.RadioGroup {...props} />;
}

export type MenuRadioItemProps = WithClassName<Base.RadioItem.Props>;

/** One choice of a `MenuRadioGroup`. */
export function MenuRadioItem({ className, children, ...rest }: MenuRadioItemProps) {
  return (
    <Base.RadioItem className={cn(OPTION, "ps-8", className)} {...rest}>
      <Base.RadioItemIndicator className="absolute start-3 size-2 rounded-full bg-master" />
      {children}
    </Base.RadioItem>
  );
}

export type MenuGroupProps = WithClassName<Base.Group.Props>;

export function MenuGroup(props: MenuGroupProps) {
  return <Base.Group {...props} />;
}

export type MenuGroupLabelProps = WithClassName<Base.GroupLabel.Props>;

export function MenuGroupLabel({ className, ...rest }: MenuGroupLabelProps) {
  return <Base.GroupLabel className={cn("type-label px-2 pt-2 pb-1 text-ink-muted", className)} {...rest} />;
}

export type MenuSeparatorProps = WithClassName<Base.Separator.Props>;

export function MenuSeparator({ className, ...rest }: MenuSeparatorProps) {
  return <Base.Separator className={cn("-mx-1 my-1 h-px bg-line", className)} {...rest} />;
}
