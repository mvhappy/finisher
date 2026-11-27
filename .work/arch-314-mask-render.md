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
  matte notes keep the deepest source (`via`), over-limit lists make no composites.

## Next step
- Preflight (blocked by ownership: lane B's `d51-t4c-job-details` edits these files). In
  `apps/finisherd/src/media/preflight.ts` `layerFacts` (the facts `preflight/items.rs` groups):
  per list entry whose `matte` asset is unavailable a fact `MATTE_MISSING {item, mask, matte}`;
  per item of a matte track (`RangeRefs` must list `mattes` layers, hidden tracks included) that
  is unavailable a fact on each reading item `{code, item: reader, mask, track, source}`; over 16
  masks or 4 composites a frame `MEDIA_LIMIT {limit: masks|matteTracks}` (an over-16 list's
  tracks are not composites; nested matte issues carry `via`). In `items.rs`: add
  `MEDIA_LIMIT` to `LAYER_ORDER` with a message/fix ("remove masks" / "use fewer matte
  tracks"), and let `MATTE_MISSING`'s message name `mask` when a row has it. `MATTE_MISSING` is
  an open-details entry in fin-errors (`codes/media.rs`), so no typed row is needed. Tests in
  `crates/fin-media/tests/export_preflight.rs`. The worker backstop already refuses all three
  (`export::severity`: MATTE_MISSING, source codes, MEDIA_LIMIT refuse).
- E2E (skipped for now): `scripts/e2e/layers-golden` masked case (shape, track matte, two-matte
  fold), encoded and compared at T5 by `scripts/e2e.mjs`.
- At merge time: Task 6's skew-client re-pin (see `.work/arch-314-mask-list.md`).

## Blockers/questions
- No hardware GPU adapter on this host: T1 ran on llvmpipe only; run `mask_list_within_t1`
  with `FIN_REQUIRE_GPU=1` on a hardware adapter before merge.
- `tests/feed.rs` does not build for wasm32-wasip1 (`driver_id`), pre-existing.

## Last verification
- 2026-11-27 (review fixes): cargo test -p fin-compositor (all, T1 on llvmpipe),
  -p fin-workers --bin fin-workers mattes, pictures; clippy -p fin-compositor -p fin-workers
  --all-targets -D warnings: clean; node scripts/gates.mjs: 56 of 57 then check-rust-fmt clean after cargo fmt.
