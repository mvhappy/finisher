import { NumberField as Base } from "@base-ui/react/number-field";
import { useId, type HTMLAttributes, type ReactNode } from "react";
import { cn } from "../lib/cn.ts";
import { hueStyle, type Hue } from "../lib/hue.ts";
import { Icon } from "./Icon.tsx";
import { Select, type SelectProps } from "./Select.tsx";
import { Switch, type SwitchProps } from "./Toggles.tsx";

export type InspectorSectionProps = Omit<HTMLAttributes<HTMLElement>, "title"> & {
  title: ReactNode;
  /** Controls at the end of the title row: reset, add keyframe. */
  actions?: ReactNode;
};

/** A titled group of settings in the inspector. */
export function InspectorSection({ title, actions, className, children, ...rest }: InspectorSectionProps) {
  const id = useId();
  return (
    <section aria-labelledby={id} className={cn("grid gap-1.5 border-b border-line-soft p-(--panel-padding) last:border-b-0", className)} {...rest}>
      <div className="flex min-h-7 items-center gap-2">
        <h3 id={id} className="type-label text-ink">
          {title}
        </h3>
        {actions !== undefined && actions !== null ? <div className="ms-auto flex items-center gap-0.5">{actions}</div> : null}
      </div>
      {children}
    </section>
  );
}

type Touched = {
  /** The branch whose agent last set this value. A dot in its hue marks the row. */
  hue?: Hue | undefined;
  /** Says that an agent set the value, for screen readers. */
  touchedLabel?: string | undefined;
};

/** A row is at least a small control high: the density makes it shorter, and the control size's floor covers a coarse pointer. */
const ROW = "grid min-h-(--control-sm) grid-cols-[minmax(0,5fr)_minmax(0,6fr)] items-center gap-(--control-gap)";
const LABEL = "type-ui flex min-w-0 items-center gap-1.5 text-ink-muted";

function Mark({ hue, touchedLabel }: Touched) {
  if (hue === undefined) return null;
  return (
    <span className="size-1.5 shrink-0 rounded-full bg-(--hue)" style={hueStyle(hue)} role={touchedLabel === undefined ? undefined : "img"} aria-label={touchedLabel} />
  );
}

export type InspectorRowProps = Omit<HTMLAttributes<HTMLDivElement>, "children"> &
  Touched & {
    label: ReactNode;
    /** The id to give the label, for `aria-labelledby` on the control. */
    labelId?: string | undefined;
    /** The id of the control, when it is a native field a `<label>` can point at. */
    htmlFor?: string | undefined;
    children?: ReactNode;
  };

/** One setting: its name on the left, its control on the right. */
export function InspectorRow({ label, labelId, htmlFor, hue, touchedLabel, className, children, ...rest }: InspectorRowProps) {
  return (
    <div className={cn(ROW, className)} {...rest}>
      <label id={labelId} htmlFor={htmlFor} className={LABEL}>
        <span className="truncate">{label}</span>
        <Mark hue={hue} touchedLabel={touchedLabel} />
      </label>
      {children}
    </div>
  );
}

export type InspectorNumberProps = Omit<Base.Root.Props, "className" | "children" | "render"> &
  Touched & {
    label: string;
    /** A unit shown after the number: %, px, dB, f. */
    unit?: string | undefined;
    className?: string | undefined;
  };

/**
 * A numeric setting. Type a value, step it with the arrow keys, or drag across
 * the label to scrub it.
 */
export function InspectorNumber({ label, unit, hue, touchedLabel, className, id, ...rest }: InspectorNumberProps) {
  const generated = useId();
  const inputId = id ?? generated;
  return (
    <Base.Root id={inputId} className={cn(ROW, className)} {...rest}>
      <Base.ScrubArea className={cn(LABEL, "cursor-ew-resize select-none")}>
        <label htmlFor={inputId} className="cursor-ew-resize truncate">
          {label}
        </label>
        <Mark hue={hue} touchedLabel={touchedLabel} />
        <Base.ScrubAreaCursor className="text-ink drop-shadow-[0_1px_1px_#000]">
          <Icon name="adjust" className="size-4" />
        </Base.ScrubAreaCursor>
      </Base.ScrubArea>
      <Base.Group className="flex h-(--control-sm) min-w-0 items-center rounded-control border border-line bg-room-950 transition-colors duration-quick hover:border-line-strong focus-within:border-focus data-disabled:opacity-45">
        <Base.Input className="type-code h-full w-full min-w-0 rounded-control bg-transparent px-2 text-ink outline-none" />
        {unit !== undefined ? <span className="type-code pe-2 text-[0.6875rem] text-ink-faint">{unit}</span> : null}
      </Base.Group>
    </Base.Root>
  );
}

export type InspectorSelectProps = Omit<SelectProps, "aria-label" | "aria-labelledby" | "size"> & Touched & { label: string };

/** A setting picked from a list. */
export function InspectorSelect({ label, hue, touchedLabel, className, ...rest }: InspectorSelectProps) {
  const labelId = useId();
  return (
    <div className={cn(ROW, className)}>
      <span id={labelId} className={LABEL}>
        <span className="truncate">{label}</span>
        <Mark hue={hue} touchedLabel={touchedLabel} />
      </span>
      <Select size="sm" aria-labelledby={labelId} {...rest} />
    </div>
  );
}

export type InspectorToggleProps = Omit<SwitchProps, "aria-label" | "aria-labelledby"> & Touched & { label: string };

/** A setting that is on or off. */
export function InspectorToggle({ label, hue, touchedLabel, className, id, ...rest }: InspectorToggleProps) {
  const generated = useId();
  const switchId = id ?? generated;
  const labelId = `${switchId}-label`;
  return (
    <div className={cn(ROW, className)}>
      <span id={labelId} className={LABEL}>
        <span className="truncate">{label}</span>
        <Mark hue={hue} touchedLabel={touchedLabel} />
      </span>
      <Switch id={switchId} aria-labelledby={labelId} className="justify-self-end" {...rest} />
    </div>
  );
}
