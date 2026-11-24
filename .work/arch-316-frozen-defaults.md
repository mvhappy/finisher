# arch-316-frozen-defaults

## Goal
#316 review fixes: every caption default a replay, validation, layout or render reads is
frozen in `captions/frozen_v1` (hashed); stage ABI test cleanups; plugins plan decision.

## Status
- Frozen + hashed: default style (`DEFAULTS`; the registry's advertised defaults read it),
  `stroke_default`, `box_default`, `animation_default`, `NO_BOX_PADDING`, zones (registry
  `SAFE_ZONES` = `ZONE_NAMES`; compiled-in export templates check frozen zones).
- Sweep (`eval/caption*`, `captions/*`, `layout.rs`, `params/style.rs`, `ops/util/caption.rs`,
  `ops/style_*`, `ops/caption*`, `compose/captions.rs`); not table values, commented in code:
  - `eval/caption_animate` POP_PEAK, KARAOKE_LATER, spans, easing: kind code (D5, golden).
  - `eval/caption_paint` unparsable colour → transparent (ops refuse those); unknown zone →
    whole frame (validation refuses unknown names); stroke width ≤ 0 = no stroke (meaning).
  - `eval/caption`, `captions/overflow` `/ 64.0`: 26.6 fixed-point unit.
  - `captions/align` GRID 1/1000 s: `caption.setText`'s algorithm (op meaning, D5).
  - `layout` `is_emoji`, `EMOJI_SCRIPT`: font-planning classification (measurer fingerprint).
  - Unresolvable style → `frozen_v1::default_style()` (`eval/caption`, `ops/util/caption`);
    `ops/style_remove::rebuild` diffs against it.
  - Structural, no comment needed: absent `Option`s (no max width/lines/duration/highlight),
    empty `overrides`, `u32::MAX` saturations, `MAX_CAPTION_WORDS`, registry ranges (limits,
    not defaults), `captions/blocks` + `srt` (import builders, catalogue values).
- fin-node `fonts/scan.rs` (A1, report only): `unpinned` skips a caption whose style does not
  resolve, while render falls back to the frozen default style (Inter 700): its faces are
  then never reported `FONT_UNPINNED`.

## Next step
- Review and merge into `sp4c-edit-breadth`.

## Blockers/questions
- None.

## Last verification
- `cargo test -p fin-core -p fin-plugin-api -p fin-media`, clippy `--all-targets -D warnings`
  on the three, `cargo fmt --check`, `node scripts/check-file-size.mjs`: green.
