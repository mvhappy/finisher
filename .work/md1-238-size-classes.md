# md1-238-size-classes

## Goal
#238: a look drawing a template above 256 px needs a kept pass at that size class
(1024/2048/4096/8192, `media.templateSizeCheck` v1); the first look triggers it (Fable design, MD1 brief).

## Status
- Implemented: fin-media classes/params, worker `run_sized` + hooks, lotties `size_gate`, host kind,
  queue (`ensure` with side), `checkSized` seam, onSucceeded wiring, spec §11.1 + D17 rows.

## Next step
- Full targeted verification (cargo fin-media/fin-workers/fin-node, clippy, vitest set, tsc,
  check-generated-types, gates) and the 8192² measurements; then review.

## Blockers/questions
- Follow-up (owner B2): pre-warm the 2048 class at probe/gate time, so the first big look draws.
- Export wiring of `checkSized` is 6E Task 19.

## Last verification
- cargo: media_template_size_check 7/7, media_lottie 12/12 (GPU ran), lotties unit 7/7.
- vitest template-size-check + media-look-size-skips: 16/16.
