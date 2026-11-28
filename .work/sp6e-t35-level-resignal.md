# sp6e-t35-level-resignal (6E Task 35, #866)

## Goal
Exports signal the smallest H.264 level their stream fits (owner decision 2026-11-28); fail only
past 5.1; LEVEL_RAISED warning; un-hold mf-dx12 (EXPORT_HELD_BACK empty).

## Status
- Built and verified on Linux, Windows and macOS; spec 6 §6.1 and the 6E plan updated.
- Reviewed by Opus 5.5 (Codex at its usage limit): no blockers; the 5 optional points fixed.

## Next step
- land submit --task 866; land wait.

## Blockers/questions
- None.

## Last verification (2026-11-28)
- After the review fixes (fresh target dir): cargo test fin-codecs fin-media fin-errors
  fin-container + fin-workers bin: 967 pass; clippy -D warnings: pass; gates: 59 pass.
- Windows bench (release, FIN_REQUIRE_PLATFORM_CODECS=1): t5 windows_h264 10/10, probe_mf, policy,
  media_render_platform pass; mf_encode 15/16 (vendor MFT did not open: fails at base e4ce7757b
  too, environment). macOS (lane A): macos_h264 2/2, apple_encode heavy grain pass.
- cargo test -p fin-codecs -p fin-media -p fin-errors -p fin-workers -p fin-container: pass.
- cargo check fin-codecs --lib, fin-workers --release --lib; clippy -D warnings: pass.
- gates.mjs: 59 passed; vitest media-encoder-quality 21, media-render-* + strict-errors 113.
