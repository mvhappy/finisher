# sp7g-e13-jobs

## Goal
Plan 7G Task 13: `jobs.submit` in the modes, the long-render rule live, the unlicensed-download rule removed; review fixes applied.

## Status
- Task 13 and its review fixes are committed and pushed.
- Review follow-ups moved to Gitea issues #20 (render minutes at one head) and #21 (plan sessions and plugin guards).

## Next step
- Hand back to the coordinator for merge.

## Blockers/questions
- None.

## Last verification
- 2026-11-18, own target dir: fmt, clippy, addon builds, test:gates pass; gates pass on rerun (wasm32 std not found once).
- cargo test: only host issues fail (no AAC encoder, XCUT-16 VideoToolbox decode x2); one flake passed alone.
- pnpm test: XCUT-15, no software GPU adapter, and the watch flake (issue #32); e2e stops at render step 5 (XCUT-16/no AAC).
