# sp6e-t29: 6E Task 29, notices, fin status, undo and the caches (#827, lane l3)

## Goal
Plan 6E Task 29 (docs/superpowers/plans/2026-11-14-sub-project-6e-export.md): refresh notices, `fin status` refreshed list, undo of a refresh declines its fingerprint, old caches (media and analysis) pinned until the undo horizon, new caches queued, journal holds no path; a person's `fin asset refresh <asset> --undo` (owner, 2026-11-28); Batch I as-built notes in spec 6 §31 and arch §6.7.

## Status
- Built and committed: review findings fixed (analysis pins, store split, named tests, undo/redo, vetted row follows, pcm per asset); `--undo` end to end (CLI → `media.refresh {action: undo}` → `media/refresh-undo.ts` → aftermath).

## Next step
Re-review; merge integration; land with Task: #827; tasks done 827.

## Blockers/questions
- Owner: fin-store has no undo horizon; `refresh:<txId>` pins last until undo, asset removal or the server run ends.

## Last verification
2026-11-28: cargo test -p fin-node 366 passed/1 ignored; fin cli_asset_refresh 19, cli_asset_refresh_undo 4, cli_output_schema 12, view_tests 1; clippy fin+fin-node --all-targets -D warnings clean; vitest (media-refresh*, vetted, pcm, proxy, protected, protocol, contracts output-conventions/scopes, packages/fin-node/test) 475 passed, 1 load flake (binding.test.ts, passes alone; noted on #859); finisherd typecheck clean; gates: 58 of 59 passed, rustfmt drift in cli_asset_refresh_undo.rs fixed and check-rust-fmt re-run clean.
