# l4-218-libuv-bound

## Goal
#218 NODE-10: one shared limiter (budget, lanes, one deadline, stuck places) for every fs call
on a user's path in finisherd; fin-probe's permit lets go of a holder stalled past its hold.

## Status
- Re-check of 44da7237c addressed (B1 mount points, B2 folder marking on every mount, S1
  relink within 25 s, N1 copy deadlines 25 s, N2 no folder at/above home); awaiting review.

## Next step
Coordinator review.

## Blockers/questions
- None.

## Last verification
- `pnpm --filter finisherd typecheck` (node 24.22.2): clean, at 32665bc1d.
- `pnpm exec vitest run` on the 77 affected files (limiter, mounts, families, callers,
  asset-url, font-url, svg-verdict, legacy-relink, linked folders, destinations, media-render,
  vetted, chain, warm, agent path worker, ...): 77 files, 1487 passed, 2 skipped, at 32665bc1d.
- `cargo clippy -p fin-probe -p fin-errors --all-targets -D warnings`: clean (no Rust since).
