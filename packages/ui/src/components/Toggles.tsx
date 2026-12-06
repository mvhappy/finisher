import { Checkbox as BaseCheckbox } from "@base-ui/react/checkbox";
import { Slider as BaseSlider } from "@base-ui/react/slider";
import { Switch as BaseSwitch } from "@base-ui/react/switch";
import { cn } from "../lib/cn.ts";
import { TOUCH_AREA, type WithClassName } from "../lib/styles.ts";
import { Icon } from "./Icon.tsx";

export type SwitchProps = WithClassName<BaseSwitch.Root.Props>;

/** An on/off setting that applies at once. Name it with a `<label>` or `aria-label`. */
export function Switch({ className, ...rest }: SwitchProps) {
  return (
    <BaseSwitch.Root
      className={cn(
        "inline-flex h-5 w-9 shrink-0 items-center rounded-full border border-line-strong bg-room-950 p-0.5",
        "transition-colors duration-quick ease-out hover:border-ink-muted data-checked:border-master data-checked:bg-master",
        "data-checked:hover:border-master-bright data-checked:hover:bg-master-bright data-disabled:pointer-events-none data-disabled:opacity-45",
        "focus-visible:rounded-full",
        TOUCH_AREA,
        className,
      )}
      {...rest}
    >
      <BaseSwitch.Thumb className="size-3.5 rounded-full bg-ink-muted transition-[translate,background-color] duration-base ease-ripple data-checked:translate-x-4 data-checked:bg-on-master rtl:data-checked:-translate-x-4" />
    </BaseSwitch.Root>
  );
}

export type CheckboxProps = WithClassName<BaseCheckbox.Root.Props>;

/** A box to tick. Name it with a `<label>` or `aria-label`. */
export function Checkbox({ className, ...rest }: CheckboxProps) {
  return (
    <BaseCheckbox.Root
      className={cn(
        "inline-grid size-[1.125rem] shrink-0 place-items-center rounded-[0.25rem] border border-line-strong bg-room-950 text-on-master",
        "transition-colors duration-quick ease-out hover:border-ink-muted data-checked:border-master data-checked:bg-master",
        "data-indeterminate:border-master data-indeterminate:bg-master data-disabled:pointer-events-none data-disabled:opacity-45",
        "focus-visible:rounded-[0.25rem]",
        TOUCH_AREA,
        className,
      )}
      {...rest}
    >
      <BaseCheckbox.Indicator
        className="animate-wipe data-unchecked:hidden"
        render={(props, state) => (
          <span {...props}>
            <Icon name={state.indeterminate ? "minus" : "check"} className="size-3.5" strokeWidth={2.25} />
          </span>
        )}
      />
    </BaseCheckbox.Root>
  );
}

export type SliderProps = WithClassName<BaseSlider.Root.Props> & {
  /** Names the thumb for screen readers. */
  label: string;
  /** Names each thumb of a range; falls back to `label`. */
  thumbLabels?: readonly string[] | undefined;
};

/** A track with a thumb for picking a number, or two thumbs for a range. */
export function Slider({ className, label, thumbLabels, value, defaultValue, ...rest }: SliderProps) {
  const sample = value ?? defaultValue;
  const count = Array.isArray(sample) ? sample.length : 1;
  return (
    <BaseSlider.Root
      className={cn("w-full data-disabled:opacity-45", className)}
      {...(value !== undefined ? { value } : {})}
      {...(defaultValue !== undefined ? { defaultValue } : {})}
      {...rest}
    >
      <BaseSlider.Control className="flex h-6 w-full touch-none items-center select-none pointer-coarse:h-10">
        <BaseSlider.Track className="h-1 w-full rounded-full bg-room-600">
          <BaseSlider.Indicator className="rounded-full bg-master" />
          {Array.from({ length: count }, (_, index) => (
            <BaseSlider.Thumb
              key={index}
              index={index}
              aria-label={thumbLabels?.[index] ?? label}
              className="size-4 rounded-full border-2 border-master bg-room-950 hover:bg-master-dim has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-offset-2 has-[:focus-visible]:outline-ink data-dragging:bg-master pointer-coarse:size-5"
            />
          ))}
        </BaseSlider.Track>
      </BaseSlider.Control>
    </BaseSlider.Root>
  );
}
