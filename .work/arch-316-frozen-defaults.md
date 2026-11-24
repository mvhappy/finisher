# arch-316-frozen-defaults

## Goal
#316 review fixes: freeze the caption stroke and box reset defaults; stage ABI test cleanups;
record the owner's pack-shader oracle decision in the plugins plan.

## Status
- Done: `frozen_v1::{stroke_default, box_default}` in the hashed tables; `Stroke::default`,
  `CaptionBox::default` and `params::style` resets read them; subfield-reset replay test.
- Done: `frozen_v1::animation_default` (render and `get_style` read it), hashed; registry
  `SAFE_ZONES` derived from the frozen zone table.
- Done: the `style` registry's defaults read `frozen_v1::DEFAULTS` (which `default_style`
  is built from); test that every advertised default is the frozen value.
- Done: `stage_abi.rs` header vector with distinct `axis_scale`, no unreachable feature arm,
  relative fixture path; plugins plan owner question 2 marked decided.

## Next step
- Review and merge into `sp4c-edit-breadth`.

## Blockers/questions
- None.

## Last verification
- `cargo test -p fin-core -p fin-plugin-api`, clippy `--all-targets -D warnings` on both,
  `cargo fmt --check`, `node scripts/check-file-size.mjs`: green.
