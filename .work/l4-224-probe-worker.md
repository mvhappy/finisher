# l4-224-probe-worker (#224, MEDIAIO-2 part 2)

## Goal
In-process probe limit 1,048,576 samples/track; above it asset.probe/asset.reprobe hand the file
to a cold `media.probe` worker (per-file read grant, RLIMIT_AS, cap 16 Mi then MEDIA_LIMIT,
fingerprint equal to in-process). Render facts read codec facts from the header. video_table
under the worker cap and the semaphore. Spec note in sp6 §6.1 MEDIAIO-2.

## Status
Implemented and pushed; awaiting coordinator review. Not merged; #224 stays open.

## Next step
Coordinator: answer the two questions below, review, land into sp4c-edit-breadth.

## Blockers/questions
- Worker cap 16 Mi > container default 10 M: decoders/render and library scan still refuse past
  10 M, so a 10M–16Mi-sample file probes but cannot render. Raise Limits::default (and bump
  PROBE_VERSION), or set the worker cap to 10 M?
- RLIMIT_AS "as svgCheck" taken as the mechanism; value 4 GiB (1 GiB cannot hold 16 Mi samples:
  measured 2.6 GiB heap peak at the cap).

## Last verification
cargo test fin-probe (release: probe_worker, probe_memory), fin-container header, fin-workers
media_probe, fin-node render_facts: pass. vitest media-probe-worker, asset-probe, asset-reprobe:
22 passed. typecheck clean. clippy -D warnings clean; fin-container, fin-probe, fin-library, fin-media, fin budget tests pass.
