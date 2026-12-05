import { Toolbar as Base } from "@base-ui/react/toolbar";
import type { ButtonHTMLAttributes, KeyboardEvent, ReactNode } from "react";
import { cn } from "../lib/cn.ts";
import type { IconName } from "../lib/icons.ts";
import { edgeIndex } from "../lib/keys.ts";
import { TOUCH_SIZE, type WithClassName } from "../lib/styles.ts";
import { Icon } from "./Icon.tsx";
import { Tooltip, type TooltipProps } from "./Tooltip.tsx";

export type IconButtonProps = Omit<ButtonHTMLAttributes<HTMLButtonElement>, "children" | "aria-label"> & {
  icon: IconName;
  /** The button's name: read by screen readers and shown in its tooltip. */
  label: string;
  /** A keyboard shortcut shown in the tooltip. */
  shortcut?: ReactNode;
  /** For a toggle: whether it is on. */
  pressed?: boolean | undefined;
  size?: "sm" | "md" | undefined;
  /** `primary` is for the one main action of a group, such as play. */
  variant?: "ghost" | "primary" | undefined;
  tooltipSide?: TooltipProps["side"];
};

/** A button that shows only an icon, with its name in a tooltip. */
export function IconButton({
  icon,
  label,
  shortcut,
  pressed,
  size = "md",
  variant = "ghost",
  tooltipSide = "top",
  className,
  type = "button",
  ...rest
}: IconButtonProps) {
  return (
    <Tooltip
      side={tooltipSide}
      content={
        <>
          {label}
          {shortcut !== undefined && shortcut !== null ? (
            <span className="type-code text-[0.6875rem] text-ink-muted">{shortcut}</span>
          ) : null}
        </>
      }
    >
      <button
        type={type}
        aria-label={label}
        aria-pressed={pressed}
        className={cn(
          "inline-grid shrink-0 place-items-center rounded-control select-none",
          "transition-[background-color,color,transform] duration-quick ease-out active:translate-y-px",
          "disabled:pointer-events-none disabled:opacity-45 aria-disabled:pointer-events-none aria-disabled:opacity-45",
          size === "md" ? "size-9" : "size-7",
          TOUCH_SIZE,
          variant === "primary"
            ? "bg-master text-on-master hover:bg-master-bright"
            : "text-ink-muted hover:bg-room-700 hover:text-ink aria-pressed:bg-master-wash aria-pressed:text-master",
          className,
        )}
        {...rest}
      >
        <Icon name={icon} className={size === "md" ? "size-5" : "size-4"} />
      </button>
    </Tooltip>
  );
}

export type ToolbarProps = WithClassName<Base.Root.Props>;

const TOOLBAR_ITEM = "button:not(:disabled), a[href], input:not(:disabled)";

/** Home and End, which Base UI's toolbar leaves out: focus the first or the last tool. */
function focusEdge(event: KeyboardEvent<HTMLElement>) {
  if (event.altKey || event.ctrlKey || event.metaKey) return;
  // In a text field of the toolbar the two keys move the caret.
  if (event.target instanceof HTMLInputElement && !["button", "checkbox", "radio"].includes(event.target.type)) return;
  const bar = event.currentTarget;
  const items = [...bar.querySelectorAll<HTMLElement>(TOOLBAR_ITEM)].filter((item) => item.closest('[role="toolbar"]') === bar);
  const index = edgeIndex(event.key, items.length);
  if (index === undefined) return;
  event.preventDefault();
  items[index]?.focus();
}

/**
 * A row (or column) of tools that is one stop in the tab order; the arrow keys
 * move between its buttons, Home and End jump to the first and the last. Name
 * it with `aria-label`.
 */
export function Toolbar({ className, onKeyDown, ...rest }: ToolbarProps) {
  const keys: NonNullable<ToolbarProps["onKeyDown"]> = (event) => {
    onKeyDown?.(event);
    if (!event.defaultPrevented) focusEdge(event);
  };
  return (
    <Base.Root
      className={cn("flex items-center gap-0.5 data-[orientation=vertical]:flex-col", className)}
      onKeyDown={keys}
      {...rest}
    />
  );
}

export type ToolbarButtonProps = IconButtonProps;

/** An icon button inside a `Toolbar`. */
export function ToolbarButton({ disabled, ...rest }: ToolbarButtonProps) {
  return <Base.Button disabled={disabled} render={<IconButton {...rest} />} />;
}

export type ToolbarGroupProps = WithClassName<Base.Group.Props>;

/** Buttons that belong together. Name the group with `aria-label`. */
export function ToolbarGroup({ className, ...rest }: ToolbarGroupProps) {
  return <Base.Group className={cn("flex items-center gap-0.5 data-[orientation=vertical]:flex-col", className)} {...rest} />;
}

export type ToolbarSeparatorProps = WithClassName<Base.Separator.Props>;

export function ToolbarSeparator({ className, ...rest }: ToolbarSeparatorProps) {
  return (
    <Base.Separator
      className={cn(
        "shrink-0 bg-line data-[orientation=horizontal]:my-1 data-[orientation=horizontal]:h-px data-[orientation=horizontal]:w-5",
        "data-[orientation=vertical]:mx-1 data-[orientation=vertical]:h-5 data-[orientation=vertical]:w-px",
        className,
      )}
      {...rest}
    />
  );
}
