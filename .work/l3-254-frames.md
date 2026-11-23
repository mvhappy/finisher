# l3-254-frames

## Goal
Gitea #254 (6B-2 Batch E media.frames leftovers), items 1-5; macOS check and exact rate counts out of scope.

## Status
- Items 1, 2, 3 and 5 done; item 4 waits on the owner (below).

## Next step
Owner picks the item 4 rule; then a test-first fix and a review before merging into sp4c-edit-breadth.

## Blockers/questions
- Item 4: media.thumbs splits like media.frames (bad shape INVALID_REQUEST, out-of-range maxSide JOB_PARAMS_INVALID at submit). Rule A: every refusal of an RPC request field is INVALID_REQUEST. Rule B: every job-payload field (shape or range) is JOB_PARAMS_INVALID.

## Last verification
- cargo test -p fin-workers (lavapipe): 521 passed, 0 failed.
- clippy -p fin-workers --all-targets -D warnings: only #512 (media_look.rs unused mut); clean with it allowed.
- vitest media-frames, media-thumbs, media-sandbox (FIN_REQUIRE_GPU=1, FIN_REQUIRE_LANDLOCK=1): 52/52.
- finisherd typecheck ok; node scripts/gates.mjs: all 52 passed.
