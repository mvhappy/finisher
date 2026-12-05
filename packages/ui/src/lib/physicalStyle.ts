import type { CSSProperties } from "react";

/**
 * A style whose sides are physical on purpose: a position measured in pixels of the viewport or of
 * a video frame (an overlay at the pointer, a handle on the preview), which does not mirror in a
 * right-to-left language. Never for layout: that is written with logical properties.
 */
export function physicalStyle(style: CSSProperties): CSSProperties {
  return style;
}
