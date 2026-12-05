# l4-fixture-stale-native

## Goal
The land queue rejected a docs-only entry on gate test scripts/e2e/fixture.test.mjs
("a fixture write leaves FIN_NODE_BINARY_DIR as it was"): @finisher/fin-node's native binary in
the runner's packages/fin-node/test/native/ was built from other Rust sources than the checkout.
A stale test-hooks build fails every entry. Make the test rebuild or skip (with a clear note)
instead of failing on a stale binary; clear/rebuild the stale build in the runner's repo.

## Status
Branch made from sp4c-edit-breadth; nothing investigated yet (worker2 reboot checkpoint).

## Next step
1. Read scripts/e2e/fixture.test.mjs and the fin-node staleness check; reproduce with a stale binary.
2. Fix the test (rebuild via the existing build hook, or skip with the reason), with a test.
3. Rebuild/clear the runner repo's packages/fin-node/test/native/ (runner host, via heavy).

## Blockers/questions
None.

## Last verification
None yet.
