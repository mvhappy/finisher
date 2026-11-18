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

## Next step
- Under the lock: red run at the test commit, green run at the head; fix what fails; then
  fmt, clippy, `cargo test -p fin-workers -p fin-media -p fin-codecs`, `pnpm e2e render`.

## Blockers/questions
- Full-set lock owned by `sp7g-c6-context` since 09:36 CET; no cargo/pnpm running at 12:20
  (stale?); not removed. Nothing built or run yet.
- Open: VideoToolbox names H.264 High 3.0–5.2 only; a level past 5.2 fails at open
  (`ENCODE_FAILED {reason: level}`), preflight does not refuse it.

## Last verification
- None yet.
