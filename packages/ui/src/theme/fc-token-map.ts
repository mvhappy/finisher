/**
 * The closed theme-token table of the plugin contract (fc §5.6) mapped onto
 * this package's tokens. Data only: the client's theme engine reads it to set
 * a theme's values, and to set the locked ones after any theme.
 */

/** Where one fc token lands: a custom property of `tokens.css`, or an attribute on the root element. */
export type FcTokenTarget = ({ property: string } | { attribute: string; value: string }) & {
  /** A locked token draws trust dialogs, attribution chrome, destructive actions or the focus ring; no theme sets it. */
  locked: boolean;
};

const themed = (property: string): FcTokenTarget => ({ property, locked: false });
const locked = (property: string): FcTokenTarget => ({ property, locked: true });

export const FC_TOKEN_MAP: Record<string, FcTokenTarget> = {
  // Colour roles.
  "bg-canvas": themed("--color-room-900"),
  "bg-surface": themed("--color-room-850"),
  "bg-elevated": themed("--color-room-800"),
  "bg-sunken": themed("--color-room-950"),
  "bg-hover": themed("--color-room-700"),
  "bg-selected": themed("--color-master-wash"),
  "fg-primary": themed("--color-ink"),
  "fg-secondary": themed("--color-ink-muted"),
  "fg-muted": themed("--color-ink-faint"),
  "fg-heading": themed("--color-ink"),
  "fg-on-accent": themed("--color-on-master"),
  "border-subtle": themed("--color-line-soft"),
  "border-default": themed("--color-line"),
  "border-strong": themed("--color-line-strong"),
  "accent-primary": themed("--color-master"),
  "accent-hover": themed("--color-master-bright"),
  "status-info": themed("--color-info"),
  "status-success": themed("--color-ok"),
  "status-warning": themed("--color-warn"),
  "timeline-playhead": themed("--color-master"),
  // A clip takes a hue only from an agent's branch, so the three kinds share the untouched clip's fill.
  "timeline-clip-video": themed("--color-room-700"),
  "timeline-clip-audio": themed("--color-room-700"),
  "timeline-clip-caption": themed("--color-room-700"),

  // Typography. The fc sizes are 11, 12, 14, 16 and 20 px; each takes the nearest step of this scale.
  "font-ui": themed("--font-sans"),
  "font-mono": themed("--font-mono"),
  "font-size-xs": themed("--text-2xs"),
  "font-size-sm": themed("--text-xs"),
  "font-size-md": themed("--text-sm"),
  "font-size-lg": themed("--text-base"),
  "font-size-xl": themed("--text-lg"),
  "font-line-height": themed("--leading-ui"),

  // Radius.
  "radius-sm": themed("--radius-screen"),
  "radius-md": themed("--radius-control"),
  "radius-lg": themed("--radius-panel"),

  // Density.
  "density-scale": themed("--density-scale"),
  "density-gap": themed("--density-gap"),
  "density-padding": themed("--density-padding"),

  // Motion. Reduced motion is a state of the document, not a value.
  "motion-duration-fast-ms": themed("--duration-quick"),
  "motion-duration-normal-ms": themed("--duration-base"),
  "motion-reduced": { attribute: "data-motion", value: "reduced", locked: false },

  // Locked: the shell's own.
  "trust-dialog-bg": locked("--color-room-850"),
  "trust-dialog-fg": locked("--color-ink"),
  "trust-dialog-border": locked("--color-line"),
  "attribution-bg": locked("--color-room-800"),
  "attribution-fg": locked("--color-ink-muted"),
  "attribution-border": locked("--color-line-soft"),
  "destructive-bg": locked("--color-danger-wash"),
  "destructive-fg": locked("--color-danger"),
  "destructive-border": locked("--color-danger-line"),
  "focus-ring": locked("--color-focus"),
  "focus-ring-offset": locked("--focus-offset"),
};
