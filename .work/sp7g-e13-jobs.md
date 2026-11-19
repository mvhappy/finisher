# sp7g-e13-jobs

## Goal
Plan 7G Task 13: `jobs.submit` in the modes, the long-render rule live, the unlicensed-download rule removed; review and re-check fixes applied.

## Status
- Task 13, its review fixes and the re-check fixes are committed; `sp7g-a1-groundwork` (d718df8a) merged in.
- Re-check: `via` passes the mode only for `plugin.hook`/`plugin.command`; #21 pinned in `plugins-hooks.test.ts`.
- Follow-ups in Gitea #20 (render minutes at one head) and #21 (plan sessions and plugin guards; separate branch after this merges).

## Next step
- Fix or relax `agent-jobs-modes.test.ts` "plan_look_and_listen_with_cold_cache" (races the commit's background first-use pcm job; see Blockers), then rerun that file and finish the set: `pnpm test`, build:test, gates, `pnpm e2e`, `pnpm sandbox:suite`.

## Blockers/questions
- `plan_look_and_listen_with_cold_cache` (line 241) fails alone, same at 52da3324 and merged 070cc439: first `media.listen` reports sourcesFromCache 1, sourcesDecoded 0 (expected 0/1). Hypothesis (not confirmed): NODE-4's background first-use pcm job (c27c43117) warms the cache before listen runs on a quiet host.

## Last verification
- 2026-11-19 on merged head 070cc439 (sp4c-edit-breadth 2e6883ca in): fmt, clippy -D warnings, fin-node build and build:test PASS; cargo test --workspace --no-fail-fast PASS (5349 passed, 0 failed, 5 ignored).
- pnpm test: 322/323 files, 5340/5375 tests pass (1 failed, 32 skipped); the one failure is the blocker above. Gates, e2e, sandbox:suite not run.
