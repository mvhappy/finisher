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

- p3b Windows run at ce25b4e44: 2 vitest failures fixed (no-replace race test platform-aware;
  preflight test waits for the lease beat, #1044's race).
- Merged sp4c-edit-breadth (#939): its remove/sweep run on this branch's walks.
- Review F1: dead pluginFileSweep removed (096fd138f). Opus re-review: SHIP.
- Fixes integration's Windows confined commit: on d9bfc47fa every confined commitJobOutput
  fails SHM_REFUSED {io, cause 5} (agent and plugin exports); at 8b45d9b3b all pass on the PC
  (p3b, fresh builds both sides), covered by the 32-case commit_confined_windows test.

## Next step
- Final gates on pc-worker at the pushed SHA; report to L3, who submits. Do not land.
- Untested: N1 (cloud folders count as folders) on a real OneDrive folder.

## Blockers/questions
- None.

## Last verification
- 5a7708970 here: clippy fin-shm (linux + x86_64-pc-windows-gnu, test-hooks, all targets,
  -D warnings) ok; cargo test -p fin-shm --features test-hooks ok; finisherd typecheck ok;
  vitest media-render-kind/-preflight/media-export-check + exports-pin 91/91.
- ce25b4e44 and 5a7708970 gates on pc-worker: 66/66.
- Merge: clippy fin-shm (linux + windows-gnu) and fin-node ok; cargo test fin-shm ok;
  finisherd typecheck ok; vitest render-kind/-preflight/plugin-file-export 113/113.
- 8b45d9b3b on Windows (p3b): fin-shm tests, clippy, confined commits, plugin-file-export pass.
