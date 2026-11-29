# sp6e-t29: 6E Task 29, notices, fin status, undo and the caches (#827, lane l3)

## Goal
Plan 6E Task 29 (docs/superpowers/plans/2026-11-14-sub-project-6e-export.md): refresh notices, `fin status` refreshed list, undo of a refresh declines its fingerprint, old caches (media and analysis) pinned until the undo horizon, new caches queued, journal holds no path; a person's `fin asset refresh <asset> --undo` (owner, 2026-11-28); Batch I as-built notes in spec 6 §32 and arch §6.7.

## Status
- Aftermath derived from the log: 495a645e0, 11be4354e, 6a7ac6c7e.
- Review 4 fixed: bb56591a8 (fin-store `log_of_asset`), e786f3d83 (fin-node `logOfAsset`), 0631496eb (asset-only reader, hashed holder key, pin after success, copy-from vetting, copies of reverts/undos, re-add, settle, spec 6 §32.2).
- Review 5 fixed: 676d16f2f (reader stops at the add, narrowed gap check), 9eb47a179 + 3ab0544d4 (`before ?? null`), d65f61f69 (pins per project), aef8e52e2 (only a gap is a gap), 2f2055d97 (plain import not reconciled, both registries counted), 6b548570c (§32.2).
- Review 6 fixed: f94e53df1 (only a placeholder add is the asset's add, both readers, §32.2), 31af7f030 (reconcile log keeps the code).

## Next step
Review of 4adb44c6b..HEAD (review 6's fixes); merge integration; land with Task: #827; tasks done 827.

## Blockers/questions
- Owner: a `history.drop` from before a restart is not seen (its refresh is pinned again when its asset is next touched, until the run ends); recorded in §32.2's residuals.
- Owner: must-fix 1's vector (a copy whose old content is a person's unvetted file) is refused by the engine (SAME_PARAM, DEPENDS_ON_SKIPPED); guarded anyway, tested on crafted records.
- Residual (§32.2): a copy of an undo of a merge group takes nothing back (the group's records are not read by its mergeId).

## Last verification
2026-11-28: cargo test -p fin-store -p fin-node 1948 passed; clippy -D warnings (both) clean; fmt clean; fin-node build:test; vitest media-refresh* (7), media-vetted, protected, protocol, contracts output-conventions + scopes, fin-node engine: 13 files 263 passed; cargo test -p fin --test cli_asset_refresh_undo 4 passed; finisherd typecheck clean; gates 59/59.
