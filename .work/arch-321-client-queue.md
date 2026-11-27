# arch-321-client-queue — handoff

## Goal
Arch D50 plan Task 5 (#840, #321): `PendingQueue` in `packages/preview` over the wasm core's pending
txs; `PreviewSession` hooks (held handle on a lost stream); generated wire types (`schemars` in
fin-wasm via fin-store's `export_schema`); harness `pending` step (hash and drawn halves).

## Status
- Queue, hooks, fakes, 20 unit tests: written, green; mutation-checked.
- Generated types: `PendingEvent`/`PendingRow`/`PendingSendForm`/`PendingProposed` via `fin-wasm` feature `schema`.
- Harness `pending` step written (`harness/client-pending.ts`, spec step, gate-steps.json); not run yet.
- Fable judge asked on 5 open points (drop error code, lag, REV_UNAVAILABLE, transport/resend, carried tx).

## Next step
Apply the judge's rulings; record them in plan Task 5; regen fixpoint; tsc x3; wasm rebuild; harness run.

## Blockers/questions
- None yet (judge pending).

## Last verification
- `vitest run test/pending.test.ts test/snapshot.test.ts` green (2026-11-27).
