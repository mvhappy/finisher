# l4-224-probe-worker (#224, MEDIAIO-2 part 2)

## Goal
In-process probe limit 1,048,576 samples/track; above it asset.probe/asset.reprobe hand the file
to a cold `media.probe` worker (per-file read grant, RLIMIT_AS, cap 16 Mi then MEDIA_LIMIT,
fingerprint equal to in-process). Render facts read codec facts from the header. video_table
under the worker cap and the semaphore. Spec note in sp6 §6.1 MEDIAIO-2.

## Status
- [ ] fin-container: samples peak hook, header-only codec facts
- [ ] fin-probe: in-process/worker caps, hand-off signal, video_table at worker cap
- [ ] fin-media params + fin-node validate + regen TS types
- [ ] fin-workers media.probe (cold, RLIMIT_AS)
- [ ] fin-node render facts from header
- [ ] finisherd kind + probeFor hand-off
- [ ] spec note

## Next step
fin-container tests + code.

## Blockers/questions
- Worker cap 16 Mi vs container default 10 M (render workers still refuse past 10 M).
- RLIMIT_AS "as svgCheck" (1 GiB) cannot hold 16 Mi samples (~165 B each); sized to the cap.

## Last verification
none yet
