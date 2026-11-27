# arch-314-mask-render

## Goal
Vocabularies plan Task 7 (arch D47, #314): the mask list in both compositors (GPU and CPU
reference), stacked on `arch-314-mask-list` (Task 6). Merge Tasks 6 and 7 together.

## Status
- Built and verified: mask list stage (fold), analytic shapes, track-matte composites per
  timeline instance, limits (16 masks, 4 composites), adjustment fold, caption quads, bypass,
  worker `mask_matte`/`entry_matte`, T0 goldens (`golden/mask_list.json`), GPU T1 (llvmpipe),
  masked export case (`tests/export.rs`, corpus 25), spec 7.4 notes (media §5.1, §11.3, §13.2,
  decision row 21). Review fixes: shape floors (half 1e-4 box px, feather 1e-3 px), nested
  matte notes keep the deepest source (`via`), over-limit lists make no composites. Preflight:
  range facts carry `masks`, `mattes`, `composites`; `layerFacts` gives reader notes,
  per-entry `MATTE_MISSING`, `MEDIA_LIMIT {masks|matteTracks}`; catalogue rows extended.

## Next step
- E2E (skipped for now): `scripts/e2e/layers-golden` masked case (shape, track matte, two-matte
  fold), encoded and compared at T5 by `scripts/e2e.mjs`.
- At merge time: Task 6's skew-client re-pin (see `.work/arch-314-mask-list.md`).

## Blockers/questions
- No hardware GPU adapter on this host: T1 ran on llvmpipe only; run `mask_list_within_t1`
  with `FIN_REQUIRE_GPU=1` on a hardware adapter before merge.
- `tests/feed.rs` does not build for wasm32-wasip1 (`driver_id`), pre-existing.

## Last verification
- 2026-11-27 (preflight, after merging sp4c-edit-breadth): cargo test -p fin-core --test
  eval_range, -p fin-media --test export_preflight --test render_types, -p fin-compositor,
  -p fin-errors, -p fin-workers --bin fin-workers mattes: pass; clippy -p fin-core -p fin-errors
  -p fin-media -p fin-compositor --all-targets -D warnings: clean; node scripts/gates.mjs: 57/57;
  vitest media-render-preflight: 28/29 (the case-folding test needs the test-hooks addon).
