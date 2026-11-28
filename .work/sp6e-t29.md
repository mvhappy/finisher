# sp6e-t29: 6E Task 29, notices, fin status, undo and the caches (#827, lane l3)

## Goal
Plan 6E Task 29 (docs/superpowers/plans/2026-11-14-sub-project-6e-export.md): refresh notices, `fin status` refreshed list, undo of a refresh declines its fingerprint, old caches (media and analysis) pinned until the undo horizon, new caches queued, journal holds no path; a person's `fin asset refresh <asset> --undo` (owner, 2026-11-28); Batch I as-built notes in spec 6 §31 and arch §6.7.

## Status
- Built and committed: `--undo` end to end; second review's findings fixed; re-review's fixed (47596db36: the aftermath after a restart, a revert's txId refused by the registry in every commit and history write; fd9c4ff86: REV_UNAVAILABLE fix generic; 5f8872c1c: spec 6 §31.2).

## Next step
Third review of 47596db36..5f8872c1c; merge integration; land with Task: #827; tasks done 827.

## Blockers/questions
- Re-review asked for (b) to "undecline B"; kept B declined, as spec 6 §31.2 and the in-run path do after a redo. Confirm.

## Last verification
2026-11-28: cargo test -p fin-store --no-fail-fast 1578 passed/4 ignored (first run: lease flake, #859 comment); cargo test -p fin-node 366 passed/1 ignored; clippy fin-store+fin-node --all-targets -D warnings clean; fin-node build:test; vitest (media-refresh*, asset-reprobe, protected, protocol, media-vetted, template-check, template-gate-server, contracts output-conventions/scopes, fin-node engine) 15 files 251 passed; finisherd typecheck clean; gates 59/59.
