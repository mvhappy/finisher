# sp6b2-e — 6B-2 Batch E

## Goal
Task 15 of the 6B-2 plan (revision 5): frame feed types, `frames` recipe v1, `Compositor::scale_feed`
and its CPU twin, the GPU identity in the key. Task 16 waits for the coordinator's review.

## Status
- Red run done on lavapipe: both test files failed to resolve the Task 15 items.
- Implemented: fin-media `frames/*`, `jobs/frames.rs`, `cache.rs` FRAMES; fin-compositor
  `scale/feed.rs`, `reference/feed.rs`, `Planes::{Rgb8, Gray8}` + `scale_feed_coded` in
  `scale/gpu.rs`, `Stage::{FeedRgb, FeedGray}`, `fs_feed_rgb`/`fs_feed_gray`; schema + TS.
- Task 15 done and verified; waiting for the coordinator's review before Task 16.

## Next step
- Task 16 (`media.frames` kind, commit, RPC) after review.

## Design decisions (record in the final report)
- Rotation: GPU scales in coded orientation, CPU permutes after readback (as thumbnails).
- rgb8 = scaled working-space R′G′B′ quantised (spec §10.1 treats it as sRGB encoding).
- gray8 = `code8(nv12::luma(clamped R′G′B′))`, full range, in the shader.
- Size: longest side `even_down(min(maxSide, longest))`; other side nearest even (halves up),
  clamped 16…even_down(own side); display side < 16 → `MEDIA_LIMIT {limit: frameFeedSize}`.
- `feed.json` holds the feed facts (not `meta.json`): `EntryMeta` is closed, built in many crates.
- `FramesRange` not `SourceRange` (fin-core's `SourceRange` would clash in the schema).
- A range is taken with `rate` only; the host plans the count (`sample_count`) and the worker
  samples exactly that many from its table (`sample_frames`), else `PLAN_MISMATCH {reason: frames}`.
- `FramesParams` adds `decoderClass`, `display`, `frames`, `only`, `projectId`, `branch`.
- `index.bin`: 16-byte header (magic, version, count), 22-byte records; pts reduced, den ≤ u32.
- Chunks `frames-<k>.bin`, 16 MiB, whole frames; items = chunks; `plan_frames` for the host.
- `FeedGpu::of(GpuAdapter)` is None without `driver_id`; `Gpu::feed_gpu()` from `AdapterSummary`.

## Blockers/questions: none.

## Last verification
- `cargo test -p fin-media --no-fail-fast`, `FIN_GPU=software FIN_REQUIRE_GPU=1 cargo test
  -p fin-compositor --no-fail-fast`, core-types generate (no drift), fmt --check, clippy
  fin-media/fin-compositor/fin-store -D warnings, `node scripts/gates.mjs` (42/42): pass.
