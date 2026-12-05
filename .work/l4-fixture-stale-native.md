# l4-fixture-stale-native

## Goal
The land queue rejected a docs-only entry on gate test scripts/e2e/fixture.test.mjs
("a fixture write leaves FIN_NODE_BINARY_DIR as it was"): @finisher/fin-node's native binary in
the runner's packages/fin-node/test/native/ was built from other Rust sources than the checkout.
A stale test-hooks build fails every entry. Make the test rebuild or skip (with a clear note)
instead of failing on a stale binary; clear/rebuild the stale build in the runner's repo.

## Status
Cause: a docs-only land plan runs `gates` without `fin-node build:test`; since #1103 a stale build
throws. Fix committed: scripts/e2e/fixture.mjs testHooksUnusable (missing or refused -> skip).

## Next step
1. Review (Neon xhigh), fix findings, land.
2. Runner's stale packages/fin-node/test/native/: ask the land owner to clear it (or it self-heals on the next build:test).

## Blockers/questions
None.

## Last verification
Old test fails on a stale stamp, new one skips with the reason; scripts/e2e tests 116 pass 2 skip; gates --fast 36/36.
