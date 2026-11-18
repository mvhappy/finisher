# sp7e2-am0b: Task AM-0 review fixes

## Goal
Review fixes of `8172cfe9` (B-1, S1–S3, N1–N6) and the full Linux set at the new head.

## Status
- Fixes done and pushed (`172cf728`, `3aae6df8`); 13 mutants killed; issue notes on #175, #176.
- Full set at `881ce174`: fmt, clippy, fin-node build PASS; cargo test 575 suites ok, 1 failure
  (`fin-workers` family_test `sleep_echo_and_flood`: flock's fd 3; passes 3/3 under `flock -o`).
- `pnpm test` ran for hours at load average ~400 (other sessions) with timeout cascades.

## Next step
- Re-run `FIN_REQUIRE_SERVER=1 pnpm test -- --maxWorkers=$H`, gates, `FIN_REQUIRE_LANDLOCK=1 pnpm e2e`
  and `pnpm sandbox:suite` under the revised wrapper (`flock -o`, `RUST_TEST_THREADS`) on a quiet host.
- Then drop this file in the last commit.

## Blockers/questions
- Host load (~400 on 12 cores) made the pnpm test run meaningless; it needs a quieter slot.

## Last verification
- See Status; at `8172cfe9`: pnpm test 1 known flake (#104), gates 40/40, e2e agent/claude/subagents.
