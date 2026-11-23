# l3-254-frames

## Goal
Gitea #254 (6B-2 Batch E media.frames leftovers), items 1-5; macOS check and exact rate counts out of scope.

## Status
- Item 1 (learned worker GPU): already on the branch (e68a2330c..9302816b0), tests in media-frames.test.ts "the worker's GPU identity".
- Item 2 (re-probe kept): done.
- Item 3 (items reported twice on a failed finish): test written (media_frames.rs).
- Item 4 (refusal codes): stopped, needs an owner decision (thumbs has the same split).
- Item 5 (Landlock through framesReads): test written (media-sandbox.test.ts).

## Next step
Build fin-node test addon, watch the tests fail, fix, commit per item.

## Blockers/questions
- Item 4: INVALID_REQUEST for every media.frames/media.thumbs request refusal, or JOB_PARAMS_INVALID for every job-payload field?

## Last verification
None yet.
