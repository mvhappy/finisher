---
slug: looks-and-effects
title: Looks and effects
summary: Applying a deliberate look as one adjustable layer with recorded settings, instead of a pile of tweaks.
version: 1
---

## When to use it

When the person asks for a style ("warmer and softer", "the film look from the reference",
"black and white for the flashback") after the shots are matched. A look should serve the story;
one that draws attention to itself is usually too strong.

## The tools

- **colorAdjust**: exposure, contrast, saturation, temperature, tint.
- **lut**: a `.cube` file added as an asset (`fin asset add looks/warm-film.cube`), applied with
  an intensity so it can be dialled back.
- **blur**: a radius in pixels, for backgrounds and softening graphics, not for faces.
- Each effect has an `enabled` switch, so you can compare with and without it without removing it.

## One look, one place

Put the look in a single effect with settings you can name and report, not spread across
several small adjustments. Where the timeline has a nested timeline item, an effect on that item
covers every shot inside it. Otherwise apply the same effect with the same settings to each clip
in the range.

**Not available yet:** creating an adjustment layer item with a command, and naming an effect.
Record the look's settings in your report instead, so it can be repeated or changed.

## The commands

- `fin effect add c7 lut --set asset=a12 --set intensity=0.6`: adds the look.
- `fin param set c7 effects.fx5.intensity 0.4`: dials it back.
- `fin param set c7 effects.fx5.enabled false`: switches it off for a comparison.
- `fin effect move c7 fx5 --index 1`: order matters; corrections usually go before the look.
- `fin effect remove c7 fx5`: removes it.
- `fin keyframe set c7 effects.fx5.intensity --at 0s 0`: animates a setting when a look must
  fade in; set a second keyframe at the end of the fade.

## Worked example

A warm film look on the three flashback clips `c7`, `c8` and `c9`, each already matched.

```
fin asset add looks/warm-film.cube
fin effect add c7 lut --set asset=a12 --set intensity=0.5
fin effect add c8 lut --set asset=a12 --set intensity=0.5
fin effect add c9 lut --set asset=a12 --set intensity=0.5
fin effect ls c7
fin look --at 40s,46s,52s --size 960x540
```

If it is too strong, lower the intensity by the same amount on all three and look again.

## What to check after

- Skin still looks like skin. A look that turns faces grey or orange has gone too far.
- The look is identical on every clip it covers; `fin effect ls c8` shows the settings.
- Corrections sit before the look in each clip's effect order.
- The shots either side of the looked range still cut well against it.

## Usual mistakes

- Adding a look before matching: it bakes the mismatch in.
- A LUT at full intensity because that is the default.
- Different settings on clips that should share one look.
- Using blur to hide focus problems; it shows as a different defect.
- Forgetting to report the settings, so nobody can repeat or adjust the look later.
