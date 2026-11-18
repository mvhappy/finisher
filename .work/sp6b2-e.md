# sp6b2-e — 6B-2 Batch E

## Goal
Task 15 of the 6B-2 plan (revision 3): frame feed types, `frames` recipe v1, `Compositor::scale_feed`
and its CPU twin, the GPU identity in the key. Task 16 waits for the coordinator.

## Status
- Moved to a host with lavapipe (this one has no Mesa Vulkan ICD). Nothing built or run yet.
- Tests (not yet run; red run owed): `fin-media/tests/frames.rs`, `fin-compositor/tests/feed.rs`.
- fin-media written: `frames/{mod,size,index_bin,sample}.rs`, `jobs/frames.rs`, `cache.rs` FRAMES.
- fin-compositor written, NOT declared yet: `src/scale/feed.rs`, `src/reference/feed.rs`.

## Next step
- Red run: park the fin-media impl, see both test files fail to resolve, restore it.
- `scale.rs`: `pub(crate) mod feed;`; `reference/mod.rs`: `pub mod feed;`.
- `scale/gpu.rs`: `Planes::{Rgb8, Gray8}` (+ Copy), `scale_feed_coded(gpu, src, coded, format)`:
  one pass from `scaled` into `rgba8unorm` (rgb, 4 bpp, alpha dropped) or `r8unorm` (gray).
- `pipelines.rs`: `Stage::{FeedRgb, FeedGray}` on the scale module; `scale.wgsl`: `fs_feed_rgb`
  (`code8(255·c)` per channel of `rgb_at`) and `fs_feed_gray` (`code8(255·luma(c))`).
- `fin-store/examples/export_schema.rs`: FramesParams, FramesResult, FeedGpu, FeedMeta,
  FramesPlanRequest, FramesPlan; `pnpm --filter @finisher/core-types generate`.
- GPU tests (`FIN_GPU=software FIN_REQUIRE_GPU=1`), gates, fmt, clippy; commit `feat(media): frame feed recipe on the GPU colour path`; push.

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
- None (no build run for this branch's code).
