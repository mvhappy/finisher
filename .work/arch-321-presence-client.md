# arch-321-presence-client (Task 9 of arch-client-additions, #844, #321)

## Goal
Presence in the client (`packages/preview/src/session/presence.ts`) and the client-path
harness's `presence` step (`gate-steps.json`, `specs/client-path.spec.ts`).

## Status
- Unit half and harness step done; specs (arch §6.6/§17, media §12), README, CI updated.
- Overlay order ruled by a Fable judge (2026-11-27), recorded in the plan.
- The step's canvas half runs only once the compositor provider (6F Task 9,
  `fu-6f-t9-canvas`) lands; until then it asserts the server-frames canvas is unchanged.

## Next step
- Review and merge (coordinator); the canvas half goes live when `fu-6f-t9-canvas` lands.

## Blockers/questions
- none

## Last verification
- preview vitest 287 passed / 5 skipped; tsc x3 clean; harness client-path 3/3 shells (x2);
  check-client-gates ok; fin-wasm test + clippy ok; `pnpm regen` fixpoint; gates.mjs 59/59.
