# arch-321-client-queue — handoff

## Goal
Arch D50 plan Task 5 (#840, #321): `PendingQueue` over the wasm core's pending txs, `PreviewSession`
hooks, generated wire types, harness `pending` step. Decisions: plan Task 5 "Decided (Fable judge,
2026-11-27)" and its "As built" note.

## Status
- Implementation, unit tests (pending.test.ts 25, snapshot.test.ts +3) and spec text committed.
- Merged sp4c-edit-breadth (generated error files regenerated with `pnpm regen --merge`).
- Harness `client-path` passes in chromium, electron, electron-open-codecs; `pending` step green.
- Plan Task 5 ticked, "As built" added.

## Next step
- Review, then merge into sp4c-edit-breadth.

## Blockers/questions
- None.

## Last verification
- 2026-11-27 after merge: preview unit 245/245, tsc x3, regen fixpoint, harness client-path 3/3
  (pending ~0.5 s each), clippy x4 (schema-only build after the fin-wasm feature-gate fix),
  cargo test -p fin-wasm, check:crate-age, gates 57/58 then rust-fmt fixed (check-rust-fmt clean).
