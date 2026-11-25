# fu-760-undo-frame

## Goal
#760: the e2e history scenario's step 14 write (seen-rev judged) passes: her own copy
(judge ruling 2026-11-25) moves her frame like her undo; oracle proof.

## Status
- Placement seed 96: oracle artefact (`ripple::based` read a linked move's members back
  through ours' shifts on the named item's track); fixed, `cases_seed96.rs`.
- Review B1/N1 fixed: a pick is her own copy only with no recovery, root on `from`, no
  other copy of the root; light origin read, failures compared.
- Built, tested, specs updated; ready to push and merge into sp4c-edit-breadth.

## Next step
- Coordinator: push to Gitea, merge.

## Blockers/questions
- None.

## Last verification
- B1/N1: fin-store seen_history/seen_rev/merge/pick/recover, --lib seen, fin-core
  test-hooks, fin-wasm pending, clippy, fmt, e2e history, gates 57/57 green.
- Seed 96 fix: measure_shares seeds 1-300 x 4096 all four runners pass; seen_rev_props
  default x30 random seeds green; fin-core test-hooks, clippy, fmt green.
- e2e history PASS; gates 57/57; fin-core test-hooks, fin-store seen_rev/tx_seen_rev/
  recover/seen_history/merge/pick/lib, fin-wasm pending, fin cli_seen_write: green.
