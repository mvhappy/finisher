# sp6f-t19: 6F Task 19 media.previewFrames

## Goal
Server-rendered preview frames (`media.previewFrames`, 6F plan Task 19, Decision 22); review fix round done, `home/sp6f` merged.

## Status
- Fix round items 1-7 done; merge of `home/sp6f` (a647f625) done, conflicts resolved as briefed.
- Cold start: 214-247 ms for 8 frames at 540x960 on lavapipe; 10 s timeout kept.

## Next step
- After the merge, run clippy -D warnings on fin-workers (test-hooks) and `node scripts/gates.mjs`. Not run because the build host's disk was full (5.8 GB free, from other sessions).

## Blockers/questions
- Disk: the build host needs space before the two checks above.
- Scope `project.read` only (plan) although the RPC submits a job; look/thumbs also take `jobs.submit`.

## Last verification (after the merge, 09:3x CET)
- tsc contracts and finisherd: pass. cargo fmt --check: clean.
- Rust media_preview_frames 5/5; fin-media lib preview_frames 3/3.
- vitest preview-frames + contracts: 12 files, 95/95.
- clippy -D warnings fin-media, fin-core, fin-node, fin-store: clean.
