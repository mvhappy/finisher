# fu-783-mirror-delete

## Goal
Fix #783: a mirrored pair's later map j removing what its earlier map i inserted no longer maps a
position only moved over that range to REMOVED (fin-core `Mapping::map_from`); drop the #599
accepted-degradation exemptions in fin-wasm tests and specs.

## Status
- Fix, tests (fin-core `shift_map.rs`, `rebase_moves.rs`; fin-wasm pinned test flipped), exemption
  removal and spec text (sp4 §4.3 Recover rule, media-engine pending ops) done.

## Next step
- Review, then merge into sp4c-edit-breadth (merges cleanly onto its current head); close #783
  citing the merge commit.

## Blockers/questions
- none

## Last verification
- fin-core full: 133 binaries, 1677 passed. Props (seen_rev, rebase, rebase_moves, 4c, shift_map,
  caption_rebase) at 4096 cases, seeds 1-3: pass.
- fin-wasm: 135 passed; own_commits_drop_nothing seed 1 at 8192 cases: pass.
- fin-store rebase/commit/seen/undo/merge/pick/replay: 158 passed. clippy -D warnings, fmt: clean.
- pnpm gates: 56/57; check-generated-types drift is the base's (fixed on its newer head).
