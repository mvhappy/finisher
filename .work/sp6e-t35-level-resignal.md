# sp6e-t35-level-resignal (6E Task 35, #866)

## Goal
Exports signal the smallest H.264 level their stream fits (owner decision 2026-11-28); fail only
past 5.1; LEVEL_RAISED warning; un-hold mf-dx12 (EXPORT_HELD_BACK empty).

## Status
- Built and verified on Linux; spec 6 §6.1 and the 6E plan updated. Awaiting review and the
  Windows/macOS runs. Not landed.

## Next step
- Run on Windows 11: fin-workers media_render_t5 windows_h264 (t5_h264_dx12_social, every T5
  H.264 row via assert_level_written, heavy_grain_social_export_signals_the_level_it_fits) and
  fin-codecs mf_encode (export_on_heavy_grain_signals_the_level_it_fits).
- Run on macOS arm64: media_render_t5 macos_h264 (h264_level_signalled) and apple_encode
  (export_on_heavy_grain_fits_the_level_hrd).

## Blockers/questions
- None.

## Last verification (2026-11-28, Linux)
- cargo test -p fin-codecs -p fin-media -p fin-errors -p fin-workers -p fin-container: pass.
- cargo check fin-codecs --lib, fin-workers --release --lib; clippy -D warnings: pass.
- gates.mjs: 59 passed; vitest media-encoder-quality 21, media-render-* + strict-errors 113.
