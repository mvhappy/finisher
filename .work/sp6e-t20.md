# sp6e-t20: 6E Task 20, H.264 export on macOS (VideoToolbox, AudioToolbox)

## Goal
Plan `docs/superpowers/plans/2026-11-14-sub-project-6e-export.md` Task 20 (+ OD4 note):
macOS rows test-first (T5 social, level signalled, AAC priming 2112, A1 AudioToolbox,
VT hang with no second H.264 candidate, iPhone portrait fixture), the export's level and
data-rate limit in the VideoToolbox session, e2e `render` H.264 rows on macOS.

## Status
- Branch from `home/sp4c-edit-breadth` e324c269; tests f3a73b37, implementation and the
  preflight level refusal on top.
- Red at f3a73b37: fin-media `export_choose` and fin-codecs `apple_encode` did not compile;
  the fin-workers macOS rows already passed (VideoToolbox's auto level equals Task 3's here).
- Green at head for fin-media, fin-codecs, fin-workers (also with
  `FIN_REQUIRE_PLATFORM_CODECS=1`) after test fixes (data-rate row on grain,
  `skip_refuses_by_severity` on VideoToolbox); only #233's
  `job_media_hw_is_the_decoder_that_opened` still fails. fmt, clippy, `pnpm e2e render` green.

## Next step
- Ready to land into `sp4c-edit-breadth` (coordinator), after the data-rate question below.

## Blockers/questions
- VideoToolbox's `DataRateLimits` is not a hard cap: on heavy grain (±32) the first second
  reaches 41 Mb/s against an 18 Mb/s limit. Owner: accept, or enforce the level's peak
  another way (e.g. a QP floor for the first frames)?
- `social_export_from_portrait_iphone_fixture` skips: no `FIN_MEDIA_FIXTURES` cache on the Mac
  (coordinator: acceptable).

## Last verification
- 11-19 CET at the head: `FIN_REQUIRE_PLATFORM_CODECS=1 cargo test -p fin-workers -p fin-media
  -p fin-codecs` green except #233's row; fmt, clippy -D warnings, `pnpm e2e render` green.
