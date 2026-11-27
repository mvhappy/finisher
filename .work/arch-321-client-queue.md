# arch-321-client-queue — handoff

## Goal
Arch D50 plan Task 5 (#840, #321): `PendingQueue` over the wasm core's pending txs, `PreviewSession`
hooks, generated wire types, harness `pending` step. Decisions: plan Task 5 "Decided (Fable judge,
2026-11-27)" and its "As built" note.

## Status
- Implementation, tests and spec text committed; review and re-check findings fixed (Fable ruling 6:
  tx.get judges a carried tx across a rewind).
- Merged sp4c-edit-breadth twice (no conflicts, no gitlink changes); not_codes.txt gains three env
  var names integration raised (every_raised_code_has_a_row failed on integration itself).

## Next step
- Owner lands it into sp4c-edit-breadth.

## Blockers/questions
- None.

## Last verification
- 2026-11-27 on dbf96b4a4: preview suite 272/272, tsc x3, cargo test fin-wasm fin-errors,
  fin-store integration_rewind, clippy x5, regen fixpoint, harness client-path 3/3, gates 59/59.
