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
  `job_media_hw_is_the_decoder_that_opened` still fails.
- Integration merged; e2e step 5 runs the real export on macOS only (Windows: #234).

## Next step
- Ready to land into `sp4c-edit-breadth` (coordinator).

## Blockers/questions
- `social_export_from_portrait_iphone_fixture` skips: no `FIN_MEDIA_FIXTURES` cache on the Mac
  (coordinator: acceptable).

## Last verification
- 11-19 01:10 CET after merging integration 48fd57be: fmt, clippy -D warnings green;
  `FIN_REQUIRE_PLATFORM_CODECS=1 cargo test -p fin-workers -p fin-media -p fin-codecs` green
  except #233's row; rate row 3× green (14.95 Mb/s limited, 18.50 unlimited vs 18);
  `pnpm e2e render` (real H.264 export) and `node --test scripts/e2e/render-lib.test.mjs` green.
