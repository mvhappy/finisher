# sp6b2-e — 6B-2 Batch E

## Goal
Tasks 15 and 16 of the 6B-2 plan (revision 5): frame feeds on the GPU colour path, then the
`media.frames` kind, commit and RPC. Review fixes B1, S1–S3, O4 on Task 15 first.

## Status
- Task 15 + review fixes done and pushed (5b337ab6).
- Task 16 implemented: worker `media/frames.rs` (5 tests pass on lavapipe), fin-media
  chunks + check_entry, fin-node bindings, finisherd kind/RPC/entry check, contracts.

## Next step
- Coordinator review of Task 16; then Batch F (Tasks 17–19).
- Open: macOS worker sandbox must allow reading SystemVersion.plist (else one adapterChanged
  re-key per request); exact rate counts need the video track's end in MediaInfo.

## Decisions / deviations (final report)
- S1: the host plans a rate from MediaInfo.duration (no video-track end in the probe), so a
  rate's planned count is an upper bound; the worker ends at the video, trailing chunks empty.
- S2: a range is taken with a rate only (a stride range needs the table to place frames).
- S3: no central MEDIA_LIMIT list exists; FEED_LIMITS in fin-media `frames/mod.rs`.
- B1: FeedGpu.name; driver_id = digest(backend, name, OS build) when driver strings are empty.
- Task 15 decisions as accepted (rotation on CPU, feed.json, FramesRange, extra params, …).

## Blockers/questions: none.

## Last verification
- fin-media, fin-compositor feed, fin-workers (all, lavapipe), finisherd suite (4623 pass;
  2 fails fixed or env: fake-codex unbuilt), typecheck, fmt, clippy, gates 42/42: pass.
