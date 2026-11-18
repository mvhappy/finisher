# sp6f-t19: 6F Task 19 media.previewFrames

## Goal
Server-rendered preview frames (`media.previewFrames`, 6F plan Task 19, Decision 22).

## Status
- Review round, merge of `home/sp6f` and the Mac re-review (approved at e12b5706) done.
- Polish round O1-O4 and the Mac `FIN_GPU` note done; ready to merge.

## Next step
- Merge into `sp6f`.

## Blockers/questions
- Owner: scope is `project.read` only (plan) although the RPC submits a job; look/thumbs also take `jobs.submit`.

## Last verification (polish round, Linux, lavapipe, FIN_REQUIRE_GPU=1)
- Rust media_preview_frames 5/5; fin-media lib preview_frames 3/3; cargo fmt --check clean.
- clippy -D warnings fin-media and fin-workers (test-hooks): clean.
- tsc contracts and finisherd: pass.
- vitest preview-frames 11/11; contracts 11 files, 84/84.
