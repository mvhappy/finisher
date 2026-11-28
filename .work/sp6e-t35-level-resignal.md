# sp6e-t35-level-resignal (6E Task 35, #866)

## Goal
Exports signal the smallest H.264 level their stream fits (owner decision 2026-11-28); fail only
past 5.1; LEVEL_RAISED warning; un-hold mf-dx12 (EXPORT_HELD_BACK empty).

## Status
- Code and Linux tests in; regen done.
- Spec 6 §6.1 amendment, plan Task 33 note and Task 35 tick pending.

## Next step
- Docs, then full verification (cargo test/check/clippy, gates, vitest media-encoder-quality).

## Blockers/questions
- Windows rows (t5_h264_dx12_social, export_on_heavy_grain_signals_the_level_it_fits,
  heavy_grain_social_export_signals_the_level_it_fits, assert_level_written rows) and macOS
  rows (h264_level_signalled, export_on_heavy_grain_fits_the_level_hrd) need their hosts.

## Last verification
- fin-codecs fit::, fin-container mux_patch, fin-workers level/dx12, fin-media dx12: pass.
