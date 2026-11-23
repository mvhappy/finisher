# l3-254-frames

## Goal
Gitea #254 (6B-2 Batch E media.frames leftovers), items 1-5; macOS check and exact rate counts out of scope.

## Status
- Items 1-5 done; review fixes done (request fields shape+range INVALID_REQUEST {field} before any read, host gpu.* stays JOB_PARAMS_INVALID, no provisional re-probe kept, shared in-flight re-probe, sandbox skip only on noAdapter, spec note).

## Next step
Re-review, land into sp4c-edit-breadth.

## Blockers/questions
- matte.ts txId answers JOB_PARAMS_INVALID; owner to say whether the request-field rule reaches it (another stream owns it).

## Last verification
- vitest media-frames, media-thumbs, preview-frames, media-sandbox (lavapipe, FIN_REQUIRE_GPU=1 FIN_REQUIRE_LANDLOCK=1): 71/71.
- cargo test -p fin-node: 227 passed, 1 ignored; cargo test -p fin-media --test frames: 17 passed; clippy -p fin-node -p fin-media --all-targets -D warnings clean; fmt clean.
- finisherd typecheck ok; node scripts/gates.mjs: all 52 passed.
