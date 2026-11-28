# sp6e-t35-level-resignal (6E Task 35, #866)

## Goal
Exports signal the smallest H.264 level their stream fits (owner decision 2026-11-28); fail only
past 5.1; LEVEL_RAISED warning; un-hold mf-dx12 (EXPORT_HELD_BACK empty).

## Status
- Built and verified on Linux; spec 6 §6.1 and the 6E plan updated. Awaiting review and the
  Windows/macOS runs. Not landed.

## Next step
- Address review findings when they arrive.
- macOS arm64: media_render_t5 macos_h264 (h264_level_signalled), apple_encode
  (export_on_heavy_grain_fits_the_level_hrd).

## Blockers/questions
- None.

## Last verification (2026-11-28)
- Windows bench (release, FIN_REQUIRE_PLATFORM_CODECS=1): t5 windows_h264 10/10, probe_mf, policy,
  media_render_platform pass; mf_encode 15/16 (vendor MFT did not open; untouched here).
- cargo test -p fin-codecs -p fin-media -p fin-errors -p fin-workers -p fin-container: pass.
- cargo check fin-codecs --lib, fin-workers --release --lib; clippy -D warnings: pass.
- gates.mjs: 59 passed; vitest media-encoder-quality 21, media-render-* + strict-errors 113.
