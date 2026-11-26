# fu-6f-t14-audio (6F Task 14: Opus into PCM rings, the worklet, mix-ahead)

## Goal
Plan Task 14: `packages/preview/src/audio/{feeder,pcm-ring,worklet,mix-ahead}.ts`, tests
`test/{pcm-ring,feeder}.test.ts`, harness `harness/specs/audio.spec.ts`, finisherd `pcm48_files_via_media_url`.

## Status
- Rings, copy loop, feeder, readers, mix-ahead and their TS tests: green.

## Next step
- finisherd `pcm48_files_via_media_url`; harness page module and `audio.spec.ts` rows.

## Blockers/questions
- none

## Last verification
- vitest (preview audio tests) pass; `tsc -p packages/preview/tsconfig.json` clean.
