# sp7g-e13-jobs

## Goal
Plan 7G Task 13: `jobs.submit` in the modes, the long-render rule live, the unlicensed-download rule removed; review and re-check fixes applied.

## Status
- Task 13, its review fixes and the re-check fixes are committed; `sp7g-a1-groundwork` (d718df8a) merged in.
- Re-check: `via` passes the mode only for `plugin.hook`/`plugin.command`; #21 pinned in `plugins-hooks.test.ts`.
- Follow-ups in Gitea #20 (render minutes at one head) and #21 (plan sessions and plugin guards; separate branch after this merges).

## Next step
- Run the full set on the merged tree; then hand back to the coordinator for merge.

## Blockers/questions
- None.

## Last verification
- 2026-11-18: `tsc -p apps/finisherd` clean; full set pending (disk under 25 GB at the start).
