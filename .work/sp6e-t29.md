# sp6e-t29: 6E Task 29, notices, fin status, undo and the caches (#827, lane l3)

## Goal
Plan 6E Task 29 (docs/superpowers/plans/2026-11-14-sub-project-6e-export.md): refresh notices, `fin status` refreshed list, undo of a refresh declines its fingerprint, old caches (media and analysis) pinned until the undo horizon, new caches queued, journal holds no path; a person's `fin asset refresh <asset> --undo` (owner, 2026-11-28); Batch I as-built notes in spec 6 §31 and arch §6.7.

## Status
- Aftermath rewritten to derive from the log (lane decision with a design judge): 495a645e0 (fin-node per-branch holder `refresh:<branch>:<txId>`), 11be4354e (refresh-chain.ts `refreshesOf`, reconcile queue, drop, spec 6 §31.2), 6a7ac6c7e (CLI test txId format).

## Next step
Review of d59dc76f0..HEAD (the rewrite); merge integration; land with Task: #827; tasks done 827.

## Blockers/questions
- Owner: a `history.drop` from before a restart is not seen (its refresh is pinned again when its asset is next touched, until the run ends); recorded in §31.2's residuals.
- Owner: reconcile scan cap 64 pages (16384 records since the asset's add); past it, nothing is reconciled (warned). Confirm the cap.

## Last verification
2026-11-28: fin-node build:test; vitest media-refresh* (7 files), media-vetted, protected, protocol, contracts output-conventions + scopes: 12 files 230 passed; cargo test -p fin --test cli_asset_refresh_undo 4 passed; cargo test -p fin-node --test media_cache --test analysis_cache 36 + 32 passed; finisherd typecheck clean; gates 59/59.
