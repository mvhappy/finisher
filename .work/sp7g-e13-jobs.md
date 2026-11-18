# sp7g-e13-jobs

## Goal
Plan 7G Task 13: `jobs.submit` in the modes, the long-render rule live, the unlicensed-download rule removed; review and re-check fixes applied.

## Status
- Task 13, its review fixes and the re-check fixes are committed; `sp7g-a1-groundwork` (d718df8a) merged in.
- Re-check: `via` passes the mode only for `plugin.hook`/`plugin.command`; #21 pinned in `plugins-hooks.test.ts`.
- Follow-ups in Gitea #20 (render minutes at one head) and #21 (plan sessions and plugin guards; separate branch after this merges).

## Next step
- Finish the full set on the merged tree (pnpm test, gates, build:test, e2e, sandbox:suite); then hand back for merge.

## Blockers/questions
- None in the code.

## Last verification
- 2026-11-18: fmt, clippy `-D warnings`, fin-node build and build:test pass; changed test files pass.
- cargo test --workspace: only `fin-workers` `sleep_echo_and_flood` failed (lock fd 3 leaked by `flock` without `-o`); passes 14/14 with the fd closed.
