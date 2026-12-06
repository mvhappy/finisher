# @finisher/ui

The Finisher design system: tokens and React components shared by the website
(`apps/web`) and the editor. Tailwind v4 reads the tokens; components are plain
React 19 and render to static HTML when nothing needs to be interactive.

```css
@import "tailwindcss";
@import "@finisher/ui/tokens.css";
@import "@finisher/ui/base.css";
@source "<path to>/packages/ui/src";
```

## The idea

The interface is a dim grading room. Three rules follow from that, and every
screen keeps them.

1. **Picture areas are the only true black.** Surfaces use the `room-*` greys;
   `bg-screen` is for video canvases and viewers only, so the picture is always
   the darkest and most present thing on screen.
2. **Amber is the master.** `master` is the edge code on the print: the
   person's own cut, the main branch, the primary action. One primary button per
   view.
3. **Colour means an agent touched it.** The five branch hues (`branch-cyan`,
   `-magenta`, `-green`, `-violet`, `-red`) belong to agent branches. Don't use
   them for decoration. States reuse them: ok is green, danger is red, info is
   cyan, warn is the master amber.

## Type

One family, Archivo, with its width axis doing the expressive work, and Martian
Mono for timecode, commands and code. Archivo is Latin only, so `--font-sans`
names fallbacks by script after the system face: Simplified and Traditional
Chinese, Japanese, Korean, Arabic, Hebrew and Devanagari each get a macOS, a
Windows and a Noto face. Han is one script drawn differently by language, so
the East Asian faces come in the order of the nearest `lang` (`ja`, `ko`,
`zh`, and `zh-Hant`, `zh-TW`, `zh-HK`, `zh-MO` for Traditional); without one,
Simplified Chinese leads. Set `lang` on the root element, and on any text in
another language. A theme's font (fc `font-ui`) is `--font-ui`, the first part
of the stack, so it leads in every language and the fallbacks follow it. Use
the role utilities, not raw sizes:

| Utility | Use |
|---|---|
| `type-display` | The one headline of a page (widest cut) |
| `type-title` | Section headlines |
| `type-heading`, `type-subhead` | Headings inside a section, card titles |
| `type-lede` | The paragraph under a headline |
| `type-ui`, `type-label` | Controls, navigation, small labels (narrow cut) |
| `type-code` | Timecode, ids, commands, figures that change |

Sentence case everywhere. No all-caps labels, no letter-spaced eyebrows above
headings, no arrows appended to links, no middle-dot separators.

## Shape and depth

Radii carry meaning: `rounded-screen` (nearly square) for picture areas,
`rounded-control` for inputs and buttons, `rounded-panel` for surfaces,
`rounded-full` for chips. Depth comes from the room scale and a hairline
(`border-line`), then `shadow-panel` for things that float. No gradient washes
as decoration.

## Motion

Editing vocabulary, used literally:

- **Cut**: interface content appears at once or with a short wipe
  (`clip-path`), not a fade-and-slide.
- **Ripple**: when something is inserted, its neighbours move to make room
  (`ease-ripple`).
- **Dissolve**: opacity fades are for pictures only.
- **Desqueeze**: a headline may animate `--wdth` from condensed to its set
  width, once, as it enters.

The vocabulary ships as utilities: `animate-wipe`, `animate-wipe-down`,
`animate-ripple`, `animate-dissolve` and `animate-desqueeze`; `pop-wipe` for a
popup that wipes open from its anchor and cuts closed, `gate-wipe` for a sheet,
and `toast-stack` for toasts that ripple to make room.

One motion repeats: an agent at work. Its dot (on a `BranchChip` and on a
running `ToolCallRow`) fills with a wipe, cuts back to empty and fills again.
It never pulses its opacity.

Durations come from the tokens (`duration-quick`, `-base`, `-slow`, `-scene`).
Scroll-linked motion uses CSS `animation-timeline` or Motion's `scroll()`, moves
only `transform`, `opacity` and `clip-path`, and is switched off under
`prefers-reduced-motion`.

## Contrast

Text needs 4.5:1. `ink` and `ink-muted` pass on every room surface; `ink-faint`
passes only on `room-950` and `room-900`, so on a raised panel use `ink-muted`;
`ink-ghost` is for marks and rules, never for text that must be read. A field's
help and a read-only field's text are `ink-muted` because a field can sit on
any surface; its placeholder is `ink-faint` on the field's own `room-950`. A
switched-off button's text is `ink-disabled`, which passes on `fill-disabled`
and on the surfaces a button sits on. The focus ring (`focus`) stands 3:1 off
those surfaces.
The master and the five branch hues pass as text on every room surface and on
the screen. `src/lib/color.test.ts` and `src/styles/tokens.test.ts` check all
of this against the tokens, and the figures on the website's `/design/colour`
are computed the same way.

**High contrast.** `data-contrast="high"` on the root element is a second dark
theme: the surfaces stay, and text, lines and hues move away from them. Reading
text (`ink`, `ink-muted`) reaches 7:1 and every other text role 4.5:1 on every
room surface; a control's border reaches 3:1; the focus ring is leader white,
and so is the edge of a focused field, number or composer.
The tests read it with `readColorTokens(css, { contrast: "high" })`
(`test/support/tokens.ts`; the readers are the tests' own, not the package's).

## Density

`--density-scale` sizes three things: the control heights (`--control-sm`,
`-md`, `-lg`: 32, 40 and 48 px at scale 1), the gap between controls
(`--control-gap`, from `--density-gap`) and a panel's padding
(`--panel-padding`, from `--density-padding`). `data-density="compact"` on any
element sets the scale to 0.8 for what is inside it. No control goes under
`--control-floor` at any density: 24 px, the minimum target size, and 40 px
under a coarse pointer. `Button`, `Input`, `Select`, a `Tab` and the field of
an `InspectorNumber` take their heights from these (a tab is a medium control,
the inspector's fields small ones), and the inspector its gap, its padding and
its rows' least height (a small control's).

## Plugin themes

`src/theme/fc-token-map.ts` maps the plugin contract's closed theme-token table
onto these tokens: a custom property each, with the unit to write a bare
number in, and `data-motion="reduced"` for the one that is a state. Import it
from `@finisher/ui/fc-token-map`. No two tokens share a property, so a theme
that sets one never moves another: a role with no colour of its own here
(`heading`, `hover`, `playhead`, `clip-video`, `-audio`, `-caption`) has its
own property that starts as another colour. Locked tokens (trust dialogs,
attribution chrome, destructive actions, the focus ring) are marked; their
properties (`trust-*`, `attribution-*`, `danger`, `danger-line`,
`danger-wash`, `focus`, `--focus-offset`) are written out in `tokens.css` and
point at nothing a theme sets. `heading`, `trust-*` and `attribution-*` are
for the editor's shell; no component here draws with them yet.

## Components

Components take `className`, forward the rest of their props, and carry no
text of their own: each user-facing string, including every accessible name,
is a prop, so the editor can pass it from its message catalogue (spec 17.1).

A component's default size gives way to a `size-*` class you pass
(`withDefaultSize` in `src/lib/cn.ts`). For any other property, do not pass a
class that fights one the component already sets: with two classes for one
property, the stylesheet's order decides, not the order you wrote them in.

**States.** Hover lightens a surface or brightens an edge. Selection is amber.
The focus ring is amber too, except on a control whose selection mark is an
amber outline (a clip, a branch chip, the playhead), where it is white, so the
two are never mistaken. A field takes the same ring as any control and turns
its edge to the `focus` colour; an invalid field keeps its red edge inside the
ring. A disabled button keeps its shape and takes `ink-disabled`, giving up its
amber or its red; other disabled controls are at 45% opacity.

**Touch.** Under a coarse pointer every control is at least 40 px: buttons,
inputs, selects and tabs (at every density), menu rows and icon buttons grow, and
switches, checkboxes and close buttons keep their size but widen what can be
pressed (`TOUCH_SIZE` and `TOUCH_AREA` in `src/lib/styles.ts`). On a phone a
dialog sits at the bottom of the screen.

**Right-to-left.** Layout uses logical properties (`ms-*`, `ps-*`, `start-*`),
so it mirrors, the timeline included: frame 0 is at the right and the arrow
keys swap. Three things stay as they are. Timecode, commands, op codes and
branch names keep their left-to-right order (`dir="ltr"`). The `clip-path`
wipes are physical: `animate-wipe` and the toast stack run left to right in
both directions, and a popup's wipe follows the side it opens on. Icons are
not mirrored. Wrap a right-to-left app in Base UI's `DirectionProvider`, which
sliders and menus read for their arrow keys.

**Foundations.** `Button`, `Badge`, `BranchChip`, `Field`, `Input`, `Panel`,
`Kbd`, `Timecode`, `Terminal`, `Screen`, `Mark`, `Wordmark`, `Icon`, and
`BrandIcon`.

**Icons.** `Icon` draws one glyph of the set in `src/lib/icons.ts`: 20 px, one
path each, stroked at 1.5 with round ends, in the text colour. To add a glyph,
draw it on the same grid (live area 3 to 17) and add its path; no icon library.
An icon never carries meaning alone: `IconButton` requires a `label`, which is
both its accessible name and its tooltip.

**Brand logos.** `BrandIcon` draws the logo of an agent or service Finisher
works with (Claude, Codex, OpenAI, fal.ai, OpenRouter) from `src/lib/brands.ts`.
Wherever one of them is named, show its own logo beside the name, so a person
recognises it the way they do everywhere else. A brand's own colour is allowed
here: it marks an agent, which is what colour means in this system. The logos
are their owners' trademarks; use them only to name the product, unaltered.

**Primitives**, built on Base UI, which handles focus, keyboard and ARIA:
`Tabs`, `Dialog`, `Popover`, `Menu`, `Tooltip`, `Select`, `Switch`, `Checkbox`,
`Slider`, `ToastProvider` with `useToast`, and `Toolbar`. Trigger parts take
`render={<Button />}` to use a styled button. Popups sit on `room-800` with
`shadow-panel` and scroll when the screen is too short for them; a dialog is a
`rounded-sheet` over a dimmed room, never over black. In a `Toolbar` the arrow
keys move between tools and Home and End jump to the first and the last.

**Editor.** `Timeline` (with `TimelineRuler`, `TimelineClip`,
`TimelineTransition` and `Playhead` for custom layouts), `BranchBar`,
`TransactionCard`, `Conversation` with `Message`, `ToolCallRow`, `ApprovalCard`
and `Composer`, `InspectorSection` with `InspectorNumber`, `InspectorSelect`,
`InspectorToggle` and `InspectorRow`, `Viewer`, `Waveform` and `CaptionCue`.
They are driven by props and render to static HTML; handlers such as `onSeek`
and `onSelectClip` are what make them interactive. A clip, a transition or an
inspector row takes a `hue` only when an agent's branch touched it.

The playhead is a slider: an arrow moves a frame, with Shift a second, the page
keys five seconds, Home and End the ends. In a `Composer`, Enter sends and
Shift with Enter starts a new line. A `TransactionCard` or an `ApprovalCard`
drops its buttons once decided and takes the keyboard focus they held.

The maths lives in pure, tested functions under `src/lib/`: `timeline.ts`
(frames to pixels, clip layout, ruler tick steps, the playhead's keys),
`waveform.ts` (peaks to an SVG path), `keys.ts`, `timecode.ts`, `color.ts` and
`tokens.ts` (the stylesheet's tokens, by variant).
Time is counted in frames.

```sh
pnpm --filter @finisher/ui test
```

That runs this package's tests under the repository's vitest config.

The website's `/design` pages show every token and component in its states.

## Writing

Plain verbs, sentence case, the reader's words. Say what a thing does, not how
good it is. A button names its action ("Join the waitlist", "Install"). Finisher
is pre-alpha: describe the editor as designed for version 1, and never claim
users, numbers or releases that don't exist.
