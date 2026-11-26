# l4-218-libuv-bound

## Goal
#218 NODE-10: one shared limiter (budget, deadlines, stuck mounts) for every fs call on a
user's path in finisherd; fin-probe's permit lets go of a holder stalled past its hold.

## Status
- Done: gate hold; limiter; mounts.ts shared with #530; every family routed (see spec 4,
  "The libuv pool", NODE-10 as built); scrub of mount; log of stuck/answering mounts.
- Not routed (own threads or not the pool): library root canonicalisation/state probes,
  scans, native watcher, pure planners; project folders (the project's own store).

## Next step
Coordinator review.

## Blockers/questions
- None.

## Last verification
- tsc finisherd clean; clippy fin-probe/fin-errors clean.
- vitest, 77 affected files: 1475 pass, 3 failed; the asset-url and font-url ones fixed
  (rerun 55/55 pass); media-matte-sweep's sub-ms ordering passed on rerun (unrelated flake).
