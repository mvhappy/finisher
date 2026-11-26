# l4-785-bytes-cap

## Goal
#785: `where.bytesOver` binds to the bytes the commit records, not the file on disk at policy time.

## Status
- `agent/added-bytes.ts` measures each `asset.add`, and each `asset.update` naming a file (relink), through its op's fingerprint; mismatch/unreadable = unknown size (fails closed).
- Opus review (990f08d82) findings 1-4 fixed: relinks counted, module docs narrowed to the real downstream checks, `readDeadlineFor` deadline, link/FIFO-link/folder tests, real asset kind.

## Next step
- Re-review, then merge into sp4c-edit-breadth; close #785 citing the merge commit.

## Blockers/questions
- None.

## Last verification
- vitest agent-rules-bytes-over + agent-rules (CARGO_TARGET_DIR set, globalSetup on): 45/45; relink and swap tests fail on pre-fix code.
- tsc (apps/finisherd), check-file-size, check-module-escapes, check-error-ledger, check-commit-messages: pass.
