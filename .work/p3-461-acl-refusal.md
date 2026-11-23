# p3-461-acl-refusal

## Goal
#461: a native test that a plugin's refused grant table (Windows aclGrants) fails a cold and a
warm start SANDBOX_UNAVAILABLE {profile: plugin} with a sandbox exit.

## Status
- plugins-sandbox-refusal.test.ts. Reviewed by Opus 5.5 (Codex at its usage limit): no
  blockers; optional points 1 and 3 applied.

## Next step
- Land; close #461.

## Blockers/questions
- None.

## Last verification
- Windows: 17 passed (with acl-grants, sandbox-refusal); with fin-node's old spelling both
  cases fail. Linux: 2 passed (Landlock required).
