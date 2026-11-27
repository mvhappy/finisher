# arch-321-presence-client (Task 9 of arch-client-additions, #844, #321)

## Goal
Presence in the client (`packages/preview/src/session/presence.ts`): publish the local drag,
playhead and selection; draw others' drags as transient overlays; list the rest. Harness
`presence` step in `gate-steps.json` and `specs/client-path.spec.ts`.

## Status
- Unit half done: `presence.ts`, `presence-read.ts`, `ClientRpc` + ws-client methods, tests green.
- Overlay order ruled by a Fable judge (2026-11-27), recorded in the plan.

## Next step
- Harness: `client-presence.ts` (page side), second page in the spec, fake agent row (test-hooks
  fin-node, `FIN_TEST_FAKE_SCRIPTS`), "nothing stored" check; gate-steps.json + spec in one commit.
- Spec text: media §12, arch §6.6/§17 "Built", `harness/README.md`.

## Blockers/questions
- none

## Last verification
- `pnpm --filter @finisher/preview test`: 287 passed, 5 skipped; tsc (3 configs) clean.
