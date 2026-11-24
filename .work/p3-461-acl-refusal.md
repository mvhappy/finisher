# p3-461-acl-refusal

## Goal
#461: a native test that a plugin's refused grant table (Windows aclGrants) fails a cold and a
warm start SANDBOX_UNAVAILABLE {profile: plugin} with a sandbox exit.

## Status
- plugins-sandbox-refusal.test.ts. Reviewed by Opus 5.5 (Codex at its usage limit): no
  blockers; optional points 1 and 3 applied. Integration merged (7420c4930).

## Next step
- cargo test --no-fail-fast result, then land; close #461.

## Blockers/questions
- None for this branch. Integration's own Linux vitest regression (#288) filed as #615.

## Last verification (Linux, Node 24.22.2, after merging integration 7420c4930)
- plugins-sandbox-refusal + plugins-host-family: 26 passed (FIN_REQUIRE_LANDLOCK=1).
- clippy -D warnings ok; gates 53/53.
- cargo test --workspace: cli_jobs_online server_status fails (open #559, by host).
- pnpm test: 35 failed in 9 non-plugin files, also failing alone: #615 (integration, #288).
- Windows: 17 passed (with acl-grants, sandbox-refusal), earlier.
