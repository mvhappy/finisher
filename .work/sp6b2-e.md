# sp6b2-e — 6B-2 Batch E

## Goal
Tasks 15 and 16 of the 6B-2 plan (revision 5): frame feeds on the GPU colour path, then the
`media.frames` kind, commit and RPC. Review fixes B1, S1–S3, O4 on Task 15 first.

## Status
- Tasks 15 and 16 done, two review rounds fixed; Batch E ready for the coordinator's landing.

## Next step
- Coordinator lands Batch E; review leftovers become issues (listed in the final report).
- Open: macOS worker sandbox must allow reading SystemVersion.plist (else one adapterChanged
  re-key per request); exact rate counts need the video track's end in MediaInfo.

## Decisions / deviations (final report)
- S1: the host plans a rate from MediaInfo.duration (no video-track end in the probe), so a
  rate's planned count is an upper bound; the worker ends at the video, trailing chunks empty.
- S2: a range is taken with a rate only (a stride range needs the table to place frames).
- S3: no central MEDIA_LIMIT list exists; FEED_LIMITS in fin-media `frames/mod.rs`.
- A rate past the video's end is JOB_PARAMS_INVALID {reason: pastVideoEnd}; out-of-range
  times are the outOfRange count only (FramesResult carries no warnings).
- B1: FeedGpu.name; driver_id = digest(backend, name, OS build) when driver strings are empty.
- Task 15 decisions as accepted (rotation on CPU, feed.json, FramesRange, extra params, …).

## Blockers/questions: none.

## Last verification
- cargo test fin-media + fin-workers (667, lavapipe), vitest media-frames + console (38),
  cargo test -p fin output, fmt, clippy, gates (42/42 after the call-site fix): pass.
