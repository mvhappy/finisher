# fu-6f-t14-audio (6F Task 14: Opus into PCM rings, the worklet, mix-ahead)

## Goal
Plan Task 14: `packages/preview/src/audio/{feeder,pcm-ring,worklet,mix-ahead}.ts`, tests
`test/{pcm-ring,feeder}.test.ts`, harness `harness/specs/audio.spec.ts`, finisherd `pcm48_files_via_media_url`.

## Status
- All listed tests exist and pass; ready for review and merge into sp6f-preview.

## Next step
- Task 16 (player) wires `mediaPcm` into the RPC client, the feeder into the render worker and
  `QuantumBudget.path()` into `PlayerReport.audioPath`.

## Blockers/questions
- none

## Last verification
- `pnpm --filter @finisher/preview test` 100/100; harness `specs/audio.spec.ts` 5/5 in chromium,
  electron, electron-open-codecs; finisherd `pcm48_files_via_media_url` passes; preview tsc clean.
