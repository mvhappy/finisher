/** Class fragments shared by more than one component. */

/** Lets a wrapper accept a plain class name where Base UI allows a function. */
export type WithClassName<P> = Omit<P, "className"> & { className?: string | undefined };

/**
 * Under a finger a control is 40 px. `TOUCH_SIZE` grows a small square control
 * on touch screens; `TOUCH_AREA` keeps the control's size and widens only what
 * can be pressed, for controls that sit in a row of text.
 */
export const TOUCH_SIZE = "pointer-coarse:size-10";

export const TOUCH_AREA =
  "relative pointer-coarse:after:absolute pointer-coarse:after:top-1/2 pointer-coarse:after:left-1/2 " +
  "pointer-coarse:after:size-10 pointer-coarse:after:-translate-1/2 pointer-coarse:after:content-['']";

/**
 * The focus ring is amber. A control whose own selection mark is an amber
 * outline takes a white ring instead, so focus and selection stay apart.
 */
export const FOCUS_INK = "focus-visible:outline-ink";

export const POPUP =
  "pop-wipe max-h-(--available-height) overflow-y-auto rounded-panel border border-line bg-room-800 text-ink shadow-panel outline-none";

export const POSITIONER = "z-(--z-popup) outline-none";

/** A row in a menu or a list of options. */
export const OPTION =
  "type-ui relative flex min-h-8 cursor-default items-center gap-2 rounded-control px-2 py-1.5 text-ink-muted outline-none select-none " +
  "pointer-coarse:min-h-10 data-highlighted:bg-room-600 data-highlighted:text-ink data-disabled:opacity-45";
