import type { SVGAttributes } from "react";
import { cn, withDefaultSize } from "../lib/cn.ts";
import { ICONS, type IconName } from "../lib/icons.ts";

export type IconProps = Omit<SVGAttributes<SVGSVGElement>, "children" | "name"> & {
  name: IconName;
  /** Accessible name. Leave out when the icon sits beside a label or inside a labelled control. */
  title?: string | undefined;
};

/** One glyph of the Finisher icon set. Takes the text colour; size it with `size-*`. */
export function Icon({ name, title, className, ...rest }: IconProps) {
  return (
    <svg
      viewBox="0 0 20 20"
      className={cn("shrink-0", withDefaultSize("size-5", className))}
      fill="none"
      stroke="currentColor"
      strokeWidth={1.5}
      strokeLinecap="round"
      strokeLinejoin="round"
      role={title === undefined ? "presentation" : "img"}
      aria-hidden={title === undefined ? true : undefined}
      aria-label={title}
      data-icon={name}
      {...rest}
    >
      <path d={ICONS[name]} />
    </svg>
  );
}
