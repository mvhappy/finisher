# sp7g-e13-jobs

## Goal
Plan 7G Task 13: `jobs.submit` in the modes, the long-render rule live, the unlicensed-download rule removed; review and re-check fixes applied.

## Status
- Task 13, its review fixes and the re-check fixes are committed; `sp7g-a1-groundwork` (d718df8a) merged in.
- Re-check: `via` passes the mode only for `plugin.hook`/`plugin.command`; #21 pinned in `plugins-hooks.test.ts`.
- Follow-ups in Gitea #20 (render minutes at one head) and #21 (plan sessions and plugin guards; separate branch after this merges).

## Next step
- Run agent-jobs-modes.test.ts (the cold-cache test, alone and twice), then the landing full set
  (cargo test, clippy, pnpm test, gates, e2e, sandbox:suite) on the merged head; land after c8.

## Blockers/questions
- None. The cold-cache test races the server's first-use pcm48 (NODE-4); fixed in the test
  (Design 2026-11-20 under plan Task 13), not yet run.

## Last verification
- 2026-11-19 on merged head 070cc439 (sp4c-edit-breadth 2e6883ca in): fmt, clippy -D warnings, fin-node build and build:test PASS; cargo test --workspace --no-fail-fast PASS (5349 passed, 0 failed, 5 ignored).
- pnpm test: 322/323 files, 5340/5375 tests pass (1 failed, 32 skipped); the one failure is the blocker above. Gates, e2e, sandbox:suite not run.
