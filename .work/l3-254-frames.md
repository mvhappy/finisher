# l3-254-frames

## Goal
Gitea #254 (6B-2 Batch E media.frames leftovers), items 1-5; macOS check and exact rate counts out of scope.

## Status
- Items 1-5 done. Item 4 took Rule A: a media RPC's request-field refusal is INVALID_REQUEST {field}.

## Next step
Codex review, land into sp4c-edit-breadth.

## Blockers/questions
- media.previewFrames and media.look pre-checks answer INVALID_RANGE {field} for range errors, not INVALID_REQUEST; matte.ts txId answers JOB_PARAMS_INVALID. Owner to say whether Rule A reaches them (other streams own them).

## Last verification
- vitest media-frames, preview-frames, media-thumbs (lavapipe, FIN_REQUIRE_GPU=1): 57/57.
- cargo test -p fin-node: 224 passed, 1 ignored; clippy -p fin-node --all-targets -D warnings clean; fmt clean.
- finisherd typecheck ok; node scripts/gates.mjs: all 52 passed.
