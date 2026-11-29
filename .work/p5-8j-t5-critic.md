# p5-8j-t5-critic — 8J Task 5, the critic by its declared role and the person's record (#879)

## Goal
fc §3.2: critic = role declares `critic: true`; the auto-merge gate needs that and the person's
record `autoMerge.critics: [{id, sha256}]`, compared with the session's recorded hash.

## Status
- Implemented: canonicalSha256 (+fin-node), role id/sha256/critic, agent 0022, critics.ts, gate,
  policy critics + qualified roles, reviews 0005, journal qualified role, fin-core agent_role.
- New tests pass; mutation check killed by role_edited_mid_session_not_critic.

## Next step
Neighbour suites, clippy, gates; commit; push.

## Blockers/questions
- none

## Last verification
- vitest agent-critic-identity, reviews-policy-critics, fin-node canonical: pass
- cargo test -p fin-core --test events_agent_wire: 10 passed
