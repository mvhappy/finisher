# fu-1023-rederive-flake

Goal: #1023, reviews-rederive tests wait on the re-derivation's own completion, not a 150 ms quiet period.

Status: fix committed; unverified: repro + strict loop + typecheck pending.

Next step:
- Repro (git-ignored archive/fu-1023: old and new test with rederive delayed 500 ms via vi.mock): old fails, new passes.
- `FIN_STRICT_TIMING=1` vitest on apps/finisherd/test/reviews-rederive.test.ts 10x (lane C, other host).
- `pnpm --filter finisherd typecheck`.
- Comment cause and fix on #1023 (don't close).

Blockers/questions: none.

Last verification: none run (worker1 heavy queue; moved to the Mac).
