import { Select as Base } from "@base-ui/react/select";
import { cn } from "../lib/cn.ts";
import { OPTION, POPUP, POSITIONER } from "../lib/styles.ts";
import { Icon } from "./Icon.tsx";

export type SelectItem = { value: string; label: string; disabled?: boolean | undefined };

export type SelectProps = {
  items: readonly SelectItem[];
  value?: string | undefined;
  defaultValue?: string | undefined;
  onValueChange?: ((value: string) => void) | undefined;
  /** Shown while nothing is chosen. */
  placeholder?: string | undefined;
  size?: "sm" | "md" | undefined;
  disabled?: boolean | undefined;
  /** The form field name. */
  name?: string | undefined;
  id?: string | undefined;
  "aria-label"?: string | undefined;
  "aria-labelledby"?: string | undefined;
  className?: string | undefined;
};

/** A control that picks one value from a list. */
export function Select({
  items,
  value,
  defaultValue,
  onValueChange,
  placeholder,
  size = "md",
  disabled,
  name,
  id,
  className,
  ...aria
}: SelectProps) {
  return (
    <Base.Root
      items={items as SelectItem[]}
      {...(value !== undefined ? { value } : {})}
      {...(defaultValue !== undefined ? { defaultValue } : {})}
      {...(disabled !== undefined ? { disabled } : {})}
      {...(name !== undefined ? { name } : {})}
      onValueChange={(next) => {
        if (typeof next === "string") onValueChange?.(next);
      }}
    >
      <Base.Trigger
        id={id}
        className={cn(
          "type-ui inline-flex w-full items-center justify-between gap-2 rounded-control border border-line bg-room-950 text-ink select-none",
          "transition-colors duration-quick ease-out hover:border-line-strong data-popup-open:border-master data-disabled:opacity-45",
          size === "md" ? "h-(--control-md) px-3" : "h-(--control-sm) px-2 text-xs",
          className,
        )}
        {...aria}
      >
        <Base.Value className="truncate data-placeholder:text-ink-muted" placeholder={placeholder} />
        <Base.Icon className="text-ink-muted">
          <Icon name="chevron-down" className="size-4" />
        </Base.Icon>
      </Base.Trigger>
      <Base.Portal>
        <Base.Positioner className={POSITIONER} sideOffset={4} alignItemWithTrigger={false} collisionPadding={8}>
          <Base.Popup className={cn(POPUP, "min-w-(--anchor-width) p-1")}>
            <Base.List>
              {items.map((item) => (
                <Base.Item
                  key={item.value}
                  value={item.value}
                  {...(item.disabled !== undefined ? { disabled: item.disabled } : {})}
                  className={cn(OPTION, "pe-8 data-selected:text-ink")}
                >
                  <Base.ItemText>{item.label}</Base.ItemText>
                  <Base.ItemIndicator className="absolute end-2 text-master">
                    <Icon name="check" className="size-4" />
                  </Base.ItemIndicator>
                </Base.Item>
              ))}
            </Base.List>
          </Base.Popup>
        </Base.Positioner>
      </Base.Portal>
    </Base.Root>
  );
}
