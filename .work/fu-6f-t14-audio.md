# fu-6f-t14-audio (6F Task 14: Opus into PCM rings, the worklet, mix-ahead)

## Goal
Plan Task 14: `packages/preview/src/audio/{feeder,pcm-ring,worklet,mix-ahead}.ts`, tests
`test/{pcm-ring,feeder}.test.ts`, harness `harness/specs/audio.spec.ts`, finisherd `pcm48_files_via_media_url`.

## Status
- All listed tests exist and pass; review findings B1–B4, S1–S5 fixed; ready for re-review.

## Next step
- Task 16 (player) wires `mediaPcm` into the RPC client, the feeder into the render worker and
  `QuantumBudget.path()` into `PlayerReport.audioPath`.

## Blockers/questions
- none

## Last verification
- `pnpm --filter @finisher/preview test` 104/104; harness `specs/audio.spec.ts` 15/15 (chromium,
  electron, electron-open-codecs); finisherd media-pcm 26/26; fin-errors tests; preview tsc clean.
