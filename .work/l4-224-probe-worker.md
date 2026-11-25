# l4-224-probe-worker (#224, MEDIAIO-2 part 2)

## Goal
In-process probe limit 1,048,576 samples/track; above it the file goes to a cold `media.probe`
worker (per-file grant, RLIMIT_AS, cap 16 Mi then MEDIA_LIMIT, fingerprint equal to in-process).
Render facts read codecs from headers. Spec note in sp6 §6.1 MEDIAIO-2.

## Status
Implemented; Opus review B1, S1-S3, O1-O4 addressed. Awaiting coordinator re-review. #224 open.

## Next step
Coordinator: owner answer on cap (16 Mi vs 10 M) and the worker's memory size; then land.

## Blockers/questions
- Owner: WORKER_MAX_SAMPLES 16 Mi vs container default 10 M (render, scan refuse past 10 M).
- Owner: worker memory size. Heap peaks at 16 Mi/track: MP4 table 2 tracks 2,624 MiB,
  fragmented 1 track 1,984 MiB, WebM 1 video track 3,008 MiB. Two-track fragmented or WebM at
  the cap passes 4 GiB AS / 3 GiB resident and ends as a worker crash.
- Root fix (uniform stsz unexpanded) not done: needs a compact per-track sample list in
  fin-container (table.rs, audio.rs, edit_list audio_timing, fragment append, read_sample),
  ~300-400 lines with tests; PCM MOVs past ~22 s still go to the worker, past ~350 s refused.

## Last verification
See report: cargo tests (fin-container, fin-probe, fin-media, fin-library, fin-workers
media_probe, fin-node render_facts), clippy -D warnings, vitest 9 files, typecheck.
