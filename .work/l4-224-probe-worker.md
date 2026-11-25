# l4-224-probe-worker (#224, MEDIAIO-2 part 2)

## Goal
In-process probe limit 1,048,576 samples/track; above it the file goes to a cold `media.probe`
worker (per-file grant, RLIMIT_AS, cap 16 Mi then MEDIA_LIMIT, fingerprint equal to in-process).
Render facts read codecs from headers. Spec note in sp6 §6.1 MEDIAIO-2.

## Status
Implemented; review B1, S1-S3, O1-O4 addressed; uniform audio tables kept as runs (PCM MOV in process). Awaiting coordinator re-review. #224 open.

## Next step
Coordinator: owner answer on cap (16 Mi vs 10 M) and the worker's memory size; then land.

## Blockers/questions
- Owner: WORKER_MAX_SAMPLES 16 Mi vs container default 10 M (render, scan refuse past 10 M).
- Owner: worker memory size. Heap peaks at 16 Mi/track: MP4 table 2 tracks 2,624 MiB,
  fragmented 1 track 1,984 MiB, WebM 1 video track 3,008 MiB. Two-track fragmented or WebM at
  the cap passes 4 GiB AS / 3 GiB resident and ends as a worker crash.

## Last verification
Round 3: golden + long PCM tests, fin-container/probe/library/media/codecs tests, fin-workers
media_probe+media_pcm+apple_aac_probe, render_facts, clippy (+fin-codecs, fin-wasm), vitest 9 files 196 passed, typecheck: all pass.
