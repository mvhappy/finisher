# l4-785-bytes-cap

## Goal
#785: `where.bytesOver` binds to the bytes the commit records, not the file on disk at policy time.

## Status
- Fix: `agent/added-bytes.ts` measures each `asset.add` through its op's fingerprint (one handle: fstat size, fingerprint checked at that size); mismatch/unreadable = unknown size (fails closed). Commit never reads bytes; it records the fingerprint.
- Tests: `apps/finisherd/test/agent-rules-bytes-over.test.ts`. Spec 7 §7.2 `where` text updated.

## Next step
- Review, then merge into sp4c-edit-breadth; close #785 citing the merge commit.

## Blockers/questions
- None.

## Last verification
- tsc (apps/finisherd), check-file-size, check-module-escapes, check-error-ledger: pass.
- vitest agent-rules-bytes-over + agent-rules: 43/43 pass; swap test fails on the pre-fix command-rules.ts.
