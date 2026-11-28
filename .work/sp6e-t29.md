# sp6e-t29: 6E Task 29, notices, fin status, undo and the caches (#827, lane l3)

## Goal
Plan 6E Task 29 (docs/superpowers/plans/2026-11-14-sub-project-6e-export.md): refresh notices, `fin status` refreshed list, undo of a refresh declines its fingerprint, old caches (media and analysis) pinned until the undo horizon, new caches queued, journal holds no path; a person's `fin asset refresh <asset> --undo` (owner, 2026-11-28); Batch I as-built notes in spec 6 §31 and arch §6.7.

## Status
- Built and committed: `--undo` end to end; second review's and re-review's findings fixed; third review's fixed (08bfce234: several reverts undone after a restart, mixed records, `#alias` accumulates, rows follow in chain order, revert txId names its asset; c5040cf95: restart test asserts real pins; 15e9b5cc7: full-server `media.refresh {action: undo}`; 232c071fc: spec 6 §31.2).

## Next step
Review of de2bcecb7..232c071fc; merge integration; land with Task: #827; tasks done 827.

## Blockers/questions
- Re-review asked for (b) to "undecline B"; kept B declined, as spec 6 §31.2 and the in-run path do after a redo. Confirm.
- Revert txId format changed to `refresh-undo-<ulid>.<asset>.<txId>` (unlanded, no old records). Confirm.

## Last verification
2026-11-28: fin-node build:test + build; vitest media-refresh-after, -undo, -undo-server, -rpc, fin-node engine: 5 files 69 passed; cargo test -p fin --test cli_asset_refresh_undo 4 passed; finisherd typecheck clean; gates 59/59.
