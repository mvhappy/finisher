# sp6e-t20: 6E Task 20, H.264 export on macOS (VideoToolbox, AudioToolbox)

## Goal
Plan `docs/superpowers/plans/2026-11-14-sub-project-6e-export.md` Task 20 (+ OD4 note):
macOS rows test-first (T5 social, level signalled, AAC priming 2112, A1 AudioToolbox,
VT hang with no second H.264 candidate, iPhone portrait fixture), the export's level and
data-rate limit in the VideoToolbox session, e2e `render` H.264 rows on macOS.

## Status
- Branch from `home/sp4c-edit-breadth` e324c269; dependencies (6E T18, 6B-1 T4/5/8,
  6C T15/17) present.
- Failing tests written, not yet compiled or run (lock held by another session since 09:36):
  fin-workers t5/a1/platform macOS rows, `vt_hang_falls_back_none_left` (unit),
  fin-codecs `export_signals_its_level_and_caps_its_rate`, fin-media `h264_peak_within_level`;
  e2e `render` step 5 runs the H.264 export where the OS has it.
- Implementation committed unbuilt on top (VT level + DataRateLimits from `fit::h264_level`/
  `h264_peak`; the e2e oracle decodes H.264 with platform decoders). Red run: check out the
  test commit (`test(media): macOS H.264 export rows`), run, then back to the head.

- Preflight refuses an H.264 level past VideoToolbox's 5.2 (`fit::h264_level_within`),
  committed test-first, unbuilt.

## Next step
- Under the lock: red run at the test commit, green run at the head; fix what fails; then
  fmt, clippy, `cargo test -p fin-workers -p fin-media -p fin-codecs`, `pnpm e2e render`.

## Blockers/questions
- Full-set lock held by `sp7e2-am0` since 16:04 CET (11-18); still held 00:06 CET (11-19)
  after a 30-min wait with no cargo/rustc/pnpm running (stale?); not removed. Nothing
  built or run yet; needs the coordinator to clear or confirm the lock.
- `social_export_from_portrait_iphone_fixture` skips: no `FIN_MEDIA_FIXTURES` cache on the Mac
  (coordinator: acceptable, 19:10 CET).

## Last verification
- None yet.
