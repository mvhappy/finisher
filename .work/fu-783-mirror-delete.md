# fu-783-mirror-delete

## Goal
#783, design judge's ruling (option B, 2026-11-26): keep `REMOVED` on both sides. A position
strictly inside a range a mirrored pair's later map removes stays `Deleted`; the snap is reverted
(`map.rs` equals sp4c-edit-breadth's), the #599 exemption and docs restored, sp4 §4.3 states it.

## Status
- Snap reverted; tests pin it (fin-core `shift_map.rs`, `rebase_moves.rs`: #783, B1, lengthened
  range; fin-wasm `pending_head.rs`: restored drop test, B1 queue form). Spec sentences done.

## Next step
- Review, then merge into sp4c-edit-breadth; close #783 citing the merge commit.

## Blockers/questions
- none

## Last verification
- fin-core shift_map, rebase_moves, rebase_props, rebase_moves_props: pass. fin-wasm: 137 passed.
- clippy fin-core/fin-wasm --all-targets -D warnings, fmt --check: clean. pnpm gates: 57/57 passed.
