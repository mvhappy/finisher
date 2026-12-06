import type { CSSProperties } from "react";

/**
 * A style whose sides are physical on purpose: a position measured in pixels of the viewport or of
 * a video frame (an overlay at the pointer, a handle on the preview), which does not mirror in a
 * right-to-left language. For `left`, `right`, `top`, `bottom`, `inset` and a transition of them.
 * Never for layout: a side of margin, padding or border is written with logical properties here
 * too, and the layout gate refuses it (scripts/check-logical-css.mjs).
 */
export function physicalStyle(style: CSSProperties): CSSProperties {
  return style;
}
