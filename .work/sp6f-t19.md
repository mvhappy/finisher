# sp6f-t19: 6F Task 19 media.previewFrames

## Goal
Server-rendered preview frames (`media.previewFrames`, 6F plan Task 19, Decision 22): approved review's fix round, then merge `home/sp6f`.

## Status
- Fix round items 1-7 done (moved-branch replan, failure-path tests, partial alpha, id limit, nested-layers doc, per-frame bytes/renderMicros, cold-start measured).
- Cold start: 214-247 ms for 8 frames at 540x960 on lavapipe (portrait fixture, maxSide 960); 10 s timeout kept.

## Next step
- Merge `home/sp6f` (6 conflicts as briefed), verify, push.

## Blockers/questions
- Scope `project.read` only (plan) although the RPC submits a job; look/thumbs also take `jobs.submit`.

## Last verification
- Rust media_preview_frames 5/5, fin-media lib preview_frames 3/3, finisherd preview-frames 11/11 (before the merge).
