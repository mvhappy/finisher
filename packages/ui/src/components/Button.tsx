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
 * the whole button left its text under 3:1. Amber means the action is yours to
 * take, so a primary that cannot be taken gives the amber up.
 */
const VARIANT: Record<ButtonVariant, string> = {
  primary:
    "bg-master text-on-master not-disabled:hover:bg-master-bright " +
    "disabled:bg-room-700 disabled:text-ink-faint aria-disabled:bg-room-700 aria-disabled:text-ink-faint",
  secondary:
    "border border-line-strong text-ink not-disabled:hover:border-ink-muted not-disabled:hover:bg-room-800 " +
    "disabled:border-line disabled:text-ink-faint aria-disabled:border-line aria-disabled:text-ink-faint",
  ghost:
    "text-ink-muted not-disabled:hover:text-ink not-disabled:hover:bg-room-800 " +
    "disabled:text-ink-faint aria-disabled:text-ink-faint",
  danger:
    "border border-branch-red/50 text-branch-red not-disabled:hover:bg-branch-red/10 " +
    "disabled:border-branch-red/30 disabled:text-branch-red/75 aria-disabled:border-branch-red/30 aria-disabled:text-branch-red/75",
};

const SIZE: Record<ButtonSize, string> = {
  // Under a finger the small size grows to 40 px tall.
  sm: "h-8 px-3 text-xs pointer-coarse:h-10",
  md: "h-10 px-4 text-sm",
  lg: "h-12 px-6 text-base",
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
