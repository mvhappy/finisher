import type { AnchorHTMLAttributes, ButtonHTMLAttributes, ReactNode } from "react";
import { cn } from "../lib/cn.ts";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";
export type ButtonSize = "sm" | "md" | "lg";

const BASE =
  "type-ui inline-flex items-center justify-center gap-2 whitespace-nowrap select-none rounded-control " +
  "transition-[background-color,border-color,color,transform] duration-quick ease-out " +
  "not-disabled:active:translate-y-px disabled:cursor-not-allowed aria-disabled:pointer-events-none";

/*
 * A control that is switched off keeps its shape and takes set colours: fading
 * the whole button left its text under 3:1. `ink-disabled` reads at 4.5:1 on
 * `fill-disabled` and on the surfaces a button sits on. Amber means the action
 * is yours to take and red that it destroys, so a primary or a danger button
 * that cannot be taken gives its colour up.
 */
const VARIANT: Record<ButtonVariant, string> = {
  primary:
    "bg-master text-on-master not-disabled:hover:bg-master-bright " +
    "disabled:bg-fill-disabled disabled:text-ink-disabled aria-disabled:bg-fill-disabled aria-disabled:text-ink-disabled",
  secondary:
    "border border-line-strong text-ink not-disabled:hover:border-ink-muted not-disabled:hover:bg-room-800 " +
    "disabled:border-line disabled:text-ink-disabled aria-disabled:border-line aria-disabled:text-ink-disabled",
  ghost:
    "text-ink-muted not-disabled:hover:text-ink not-disabled:hover:bg-room-800 " +
    "disabled:text-ink-disabled aria-disabled:text-ink-disabled",
  danger:
    "border border-danger-line text-danger not-disabled:hover:bg-danger-wash " +
    "disabled:border-line disabled:text-ink-disabled aria-disabled:border-line aria-disabled:text-ink-disabled",
};

const SIZE: Record<ButtonSize, string> = {
  // Heights follow the density and never go under the stylesheet's floor: 24 px, and 40 px under a finger.
  sm: "h-(--control-sm) px-3 text-xs",
  md: "h-(--control-md) px-4 text-sm",
  lg: "h-(--control-lg) px-6 text-base",
};

type Common = {
  variant?: ButtonVariant | undefined;
  size?: ButtonSize | undefined;
  children?: ReactNode;
  className?: string | undefined;
};

type AsLink = Common & Omit<AnchorHTMLAttributes<HTMLAnchorElement>, "className" | "children"> & { href: string };
type AsButton = Common &
  Omit<ButtonHTMLAttributes<HTMLButtonElement>, "className" | "children"> & { href?: undefined };

export type ButtonProps = AsLink | AsButton;

/** A button, or a link styled as one when `href` is set. */
export function Button(props: ButtonProps) {
  const { variant = "primary", size = "md", className, children, ...rest } = props;
  const classes = cn(BASE, VARIANT[variant], SIZE[size], className);
  if (rest.href !== undefined) {
    return (
      <a className={classes} {...(rest as AnchorHTMLAttributes<HTMLAnchorElement>)}>
        {children}
      </a>
    );
  }
  const { type = "button", ...button } = rest as ButtonHTMLAttributes<HTMLButtonElement>;
  return (
    <button className={classes} type={type} {...button}>
      {children}
    </button>
  );
}
