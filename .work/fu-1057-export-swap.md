# fu-1057-export-swap: confine a person's media.render export (#1057)

## Goal
Gitea #1057, ruling option A: every export commits confined; on Windows `--overwrite` onto an
existing file is refused `EXPORT_DESTINATION {reason: exists}` until plan 6E Batch G.
Built on lane gem's c8a0ddce3.

## Status
- Review 1 (c8a0ddce3) B1, B2, nits: fixed (7155dee6e, ce25b4e44).
- Review 2 (1c1f64652) N1, O1, O2, O3: fixed in 5a7708970 (cloud folders are folders,
  identity-checked removal of made folders, Unix post-walk cleanup, Windows overwrite refused
  at preflight).

## Next step
- Gates for 5a7708970 on pc-worker (gates run 2 thread); then report to L3. Do not land.
- Then: p3b's Windows run at the new SHA, and a review.

## Blockers/questions
- None.

## Last verification
- 5a7708970 here: clippy fin-shm (linux + x86_64-pc-windows-gnu, test-hooks, all targets,
  -D warnings) ok; cargo test -p fin-shm --features test-hooks ok; finisherd typecheck ok;
  vitest media-render-kind/-preflight/media-export-check + exports-pin 91/91.
- ce25b4e44 gates on pc-worker: 66/66.
