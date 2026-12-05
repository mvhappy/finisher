/**
 * The closed theme-token table of the plugin contract (fc §5.6) mapped onto
 * this package's tokens. Data only: the client's theme engine reads it to set
 * a theme's values, and to set the locked ones after any theme.
 *
 * No two tokens share a target, so setting one never moves another. A themed
 * target may start as another colour by its own property
 * (`--color-heading: var(--color-ink)`); a theme sets it apart by setting the
 * property. A locked target is written out in `tokens.css` and no themed
 * target points at it, so a theme cannot reach it.
 */

/**
 * Where one fc token lands: a custom property of `tokens.css`, or an attribute
 * on the root element. fc gives a dimension and a duration as a bare number;
 * `unit` is what the engine writes after it. A colour, a font family and a
 * ratio are written as they are.
 */
export type FcTokenTarget = ({ property: string; unit?: "px" | "ms" | undefined } | { attribute: string; value: string }) & {
  /** A locked token draws trust dialogs, attribution chrome, destructive actions or the focus ring; no theme sets it. */
  locked: boolean;
};

const themed = (property: string, unit?: "px" | "ms"): FcTokenTarget => ({ property, unit, locked: false });
const locked = (property: string, unit?: "px" | "ms"): FcTokenTarget => ({ property, unit, locked: true });

export const FC_TOKEN_MAP = {
  // Colour roles.
  "bg-canvas": themed("--color-room-900"),
  "bg-surface": themed("--color-room-850"),
  "bg-elevated": themed("--color-room-800"),
  "bg-sunken": themed("--color-room-950"),
  "bg-hover": themed("--color-hover"),
  "bg-selected": themed("--color-master-wash"),
  "fg-primary": themed("--color-ink"),
  "fg-secondary": themed("--color-ink-muted"),
  "fg-muted": themed("--color-ink-faint"),
  "fg-heading": themed("--color-heading"),
  "fg-on-accent": themed("--color-on-master"),
  "border-subtle": themed("--color-line-soft"),
  "border-default": themed("--color-line"),
  "border-strong": themed("--color-line-strong"),
  "accent-primary": themed("--color-master"),
  "accent-hover": themed("--color-master-bright"),
  "status-info": themed("--color-info"),
  "status-success": themed("--color-ok"),
  "status-warning": themed("--color-warn"),
  "timeline-playhead": themed("--color-playhead"),
  // A clip takes a hue only from an agent's branch; these fill a clip no agent touched, by the kind of its track.
  "timeline-clip-video": themed("--color-clip-video"),
  "timeline-clip-audio": themed("--color-clip-audio"),
  "timeline-clip-caption": themed("--color-clip-caption"),

  // Typography. Each fc size lands on the step of this scale that plays its part; the steps' own sizes differ
  // from fc's defaults (11, 12, 14, 16 and 20 px against 11, 12, 14, 17 and 20 px) and stand until a theme sets them.
  // The first part of `--font-sans`, not the stack: a language declares the stack again, and the theme's face must still lead.
  "font-ui": themed("--font-ui"),
  "font-mono": themed("--font-mono"),
  "font-size-xs": themed("--text-2xs", "px"),
  "font-size-sm": themed("--text-xs", "px"),
  "font-size-md": themed("--text-sm", "px"),
  "font-size-lg": themed("--text-base", "px"),
  "font-size-xl": themed("--text-lg", "px"),
  "font-line-height": themed("--leading-ui"),

  // Radius.
  "radius-sm": themed("--radius-screen", "px"),
  "radius-md": themed("--radius-control", "px"),
  "radius-lg": themed("--radius-panel", "px"),

  // Density. The gap and the padding are the sizes at scale 1; the stylesheet multiplies them by the scale.
  "density-scale": themed("--density-scale"),
  "density-gap": themed("--density-gap", "px"),
  "density-padding": themed("--density-padding", "px"),

  // Motion. Reduced motion is a state of the document, not a value.
  "motion-duration-fast-ms": themed("--duration-quick", "ms"),
  "motion-duration-normal-ms": themed("--duration-base", "ms"),
  "motion-reduced": { attribute: "data-motion", value: "reduced", locked: false },

  // Locked: the shell's own.
  "trust-dialog-bg": locked("--color-trust-bg"),
  "trust-dialog-fg": locked("--color-trust-fg"),
  "trust-dialog-border": locked("--color-trust-border"),
  "attribution-bg": locked("--color-attribution-bg"),
  "attribution-fg": locked("--color-attribution-fg"),
  "attribution-border": locked("--color-attribution-border"),
  "destructive-bg": locked("--color-danger-wash"),
  "destructive-fg": locked("--color-danger"),
  "destructive-border": locked("--color-danger-line"),
  "focus-ring": locked("--color-focus"),
  "focus-ring-offset": locked("--focus-offset", "px"),
} satisfies Record<string, FcTokenTarget>;

/** The name of an fc token this package maps: the 40 a theme sets and the 11 it cannot. */
export type FcTokenName = keyof typeof FC_TOKEN_MAP;
