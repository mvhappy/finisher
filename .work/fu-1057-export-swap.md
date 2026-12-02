# fu-1057-export-swap: confine a person's media.render export (#1057)

## Goal
Gitea #1057, ruling option A: every export commits confined; on Windows `--overwrite` onto an
existing file is refused `EXPORT_DESTINATION {reason: exists}` until plan 6E Batch G.
Built on lane gem's c8a0ddce3; fixes the Opus re-review's FIX (B1, B2, three nits).

## Status
- B1: every Windows `--overwrite` fails fast + `noReplace`; fin-shm Windows confined commit
  refuses replace again (`ReplaceUnsupported`); REPLACE_UNSUPPORTED reworded; docs + spec 6 §9.1.
- B2: `hooks::after_confined_hold(depth, f)`; the subfolder mount test mounts on `cuts` while empty.
- Nits: `let _ = join` gone; `details.cleanup: "failed"` (declared in fin-errors ShmRefused)
  replaces the message match; refused walks remove the folders they made (Unix walk; Windows
  hold and any refused commit).
- Merged origin/sp4c-edit-breadth (226a08da6); contract fix ce25b4e44.

## Next step
- Gates on pc-worker for ce25b4e44 (gates run 2 thread); then report to L3. Do not land.
- Then: a real Windows run (L3 arranges) and a review.

## Blockers/questions
- None.

## Last verification
- ce25b4e44 here: clippy fin-shm (linux + x86_64-pc-windows-gnu, test-hooks, all targets,
  -D warnings) ok; cargo test -p fin-shm --features test-hooks ok; finisherd typecheck ok;
  vitest media-render-kind/-preflight/media-export-check 89/89, exports-pin 2/2.
- 226a08da6 gates on pc-worker: 3/66 failed (typecheck, fixed in ce25b4e44; 2 missing submodules).
