# sp6b2-e — 6B-2 Batch E

## Goal
Tasks 15 and 16 of the 6B-2 plan (revision 5): frame feeds on the GPU colour path, then the
`media.frames` kind, commit and RPC. Review fixes B1, S1–S3, O4 on Task 15 first.

## Status
- Task 15 + review fixes done (B1 FeedGpu name + empty-driver digest, S1 rate ends at the
  video, outOfRange, S3 FEED_LIMITS, O4 non-square + T1 numbers).
- Task 16 written, not built: fin-workers `media/frames.rs` + `tests/media_frames.rs`;
  fin-node `media/frames.rs` (mediaFramesPlan, mediaFeedGpu) + params; finisherd kind,
  `media/frames.ts`, `media/frames-entry.ts`, test; contracts `media-frames.ts`.
- fin-media Task 16 patch (FramesParams.chunks, check_entry) drafted, not applied.

## Next step
- Apply fin-media patch; red run (fin-media frames, fin-workers media_frames); register the
  kind in fin-workers `media/mod.rs`; build fin-node (build:test); run the required suites.

## Decisions / deviations (final report)
- S1: the host plans a rate from MediaInfo.duration (no video-track end in the probe), so a
  rate's planned count is an upper bound; the worker ends at the video, trailing chunks empty.
- S2: a range is taken with a rate only (a stride range needs the table to place frames).
- S3: no central MEDIA_LIMIT list exists; FEED_LIMITS in fin-media `frames/mod.rs`.
- B1: FeedGpu.name; driver_id = digest(backend, name, OS build) when driver strings are empty.
- Task 15 decisions as accepted (rotation on CPU, feed.json, FramesRange, extra params, …).

## Blockers/questions: none.

## Last verification
- fin-media tests, fin-compositor feed (lavapipe): pass with the review fixes.
