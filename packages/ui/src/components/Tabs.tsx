import { Tabs as Base } from "@base-ui/react/tabs";
import { cn } from "../lib/cn.ts";
import type { WithClassName } from "../lib/styles.ts";

export type TabsProps = WithClassName<Base.Root.Props>;

/** A set of panels with one shown at a time. */
export function Tabs({ className, ...rest }: TabsProps) {
  return <Base.Root className={cn("flex min-w-0 flex-col data-[orientation=vertical]:flex-row", className)} {...rest} />;
}

export type TabListProps = WithClassName<Base.List.Props>;

/**
 * The row of tabs. The arrow keys move between tabs and show each one's panel
 * at once; the amber marker ripples to the active tab.
 */
export function TabList({ className, children, activateOnFocus = true, ...rest }: TabListProps) {
  return (
    <Base.List
      activateOnFocus={activateOnFocus}
      className={cn(
        "relative flex gap-1 border-line data-[orientation=vertical]:flex-col data-[orientation=vertical]:border-e",
        "data-[orientation=horizontal]:overflow-x-auto data-[orientation=horizontal]:shadow-[inset_0_-1px_0_var(--color-line)]",
        className,
      )}
      {...rest}
    >
      {children}
      <Base.Indicator
        className={cn(
          "absolute bg-master transition-[translate] duration-base ease-ripple",
          "data-[orientation=horizontal]:start-0 data-[orientation=horizontal]:bottom-0 data-[orientation=horizontal]:h-0.5 data-[orientation=horizontal]:w-(--active-tab-width)",
          // Base UI measures the active tab from each edge of the list: the indicator starts at the reading side and moves from there.
          "data-[orientation=horizontal]:ltr:translate-x-(--active-tab-left) data-[orientation=horizontal]:rtl:-translate-x-(--active-tab-right)",
          "data-[orientation=vertical]:top-0 data-[orientation=vertical]:-end-px data-[orientation=vertical]:w-0.5",
          "data-[orientation=vertical]:h-(--active-tab-height) data-[orientation=vertical]:translate-y-(--active-tab-top)",
        )}
      />
    </Base.List>
  );
}

export type TabProps = WithClassName<Base.Tab.Props>;

export function Tab({ className, ...rest }: TabProps) {
  return (
    <Base.Tab
      className={cn(
        "type-ui inline-flex h-9 shrink-0 items-center gap-2 rounded-control px-3 whitespace-nowrap text-ink-muted select-none pointer-coarse:h-10",
        "transition-colors duration-quick ease-out hover:text-ink data-active:text-ink data-disabled:opacity-45",
        "focus-visible:-outline-offset-2",
        className,
      )}
      {...rest}
    />
  );
}

export type TabPanelProps = WithClassName<Base.Panel.Props>;

/** The content of one tab. It cuts in: no fade. */
export function TabPanel({ className, ...rest }: TabPanelProps) {
  return <Base.Panel className={cn("min-w-0 flex-1 pt-4 focus-visible:outline-offset-4", className)} {...rest} />;
}
