# l4-fixture-stale-native

## Goal
The land queue rejected a docs-only entry on gate test scripts/e2e/fixture.test.mjs
("a fixture write leaves FIN_NODE_BINARY_DIR as it was"): @finisher/fin-node's native binary in
the runner's packages/fin-node/test/native/ was built from other Rust sources than the checkout.
A stale test-hooks build fails every entry. Make the test rebuild or skip (with a clear note)
instead of failing on a stale binary; clear/rebuild the stale build in the runner's repo.

## Status
Cause: a land plan's `gate tests` step can run before or without `fin-node build:test`; since #1103
a stale build throws. Fixed: skip then; FIN_REQUIRE_TEST_HOOKS=1 (CI, plans that build it) fails.
Neon review: blocker (silent skip after a fresh build) and optionals fixed.

## Next step
1. Land.
2. Runner's stale packages/fin-node/test/native/: ask the land owner to clear it (or it self-heals on the next build:test).

## Blockers/questions
None.

## Last verification
Stale stamp: skips, fails under FIN_REQUIRE_TEST_HOOKS=1; land-* + check-ci tests 245/245; gates --fast 36/36.
