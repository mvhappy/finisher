import type { SVGAttributes } from "react";
import { BRANDS, type BrandName } from "../lib/brands.ts";
import { cn, withDefaultSize } from "../lib/cn.ts";

export type BrandIconProps = Omit<SVGAttributes<SVGSVGElement>, "children" | "name"> & {
  name: BrandName;
  /** Draws the mark in the text colour even when the brand has a colour of its own. */
  mono?: boolean | undefined;
  /** Set to false when the product's name is written beside the mark. */
  labelled?: boolean | undefined;
};

/**
 * The logo of an agent or service Finisher works with: Claude, Codex and the
 * providers. Use it wherever that product is named, so a person recognises it
 * the way they do everywhere else. Size it with `size-*`.
 */
export function BrandIcon({ name, mono = false, labelled = true, className, ...rest }: BrandIconProps) {
  const brand = BRANDS[name];
  return (
    <svg
      viewBox="0 0 24 24"
      className={cn("shrink-0", withDefaultSize("size-5", className))}
      fill={mono || brand.color === undefined ? "currentColor" : brand.color}
      fillRule="evenodd"
      clipRule="evenodd"
      role={labelled ? "img" : "presentation"}
      aria-hidden={labelled ? undefined : true}
      aria-label={labelled ? brand.title : undefined}
      data-brand={name}
      {...rest}
    >
      <path d={brand.path} />
    </svg>
  );
}
