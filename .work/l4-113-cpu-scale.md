# l4-113-cpu-scale

## Goal
Issue #113 decision 3: CPU scale + NV12 for software adapters (lavapipe, WARP), exact 2:1
8-bit SDR 4:2:0 only, every other shape on the GPU path, gated against the reference at T1.

## Status
- `scale/cpu.rs` (qualifies, half_nv12[_threads]) and the dispatch in `Compositor::scale_nv12`
  (`scales_on_cpu`, `set_cpu_scale`) are in; tests in `tests/scale_cpu.rs` (+ `scale_cpu/gpu.rs`).

## Next step
- Run `cargo test -p fin-compositor` (FIN_GPU=software); report to the owner.

## Blockers/questions
- Rotation, non-square pixels and a display size are refused per the brief, though
  `scale_nv12` ignores all three (coded orientation): owner may allow them.

## Last verification
- scale_cpu tests pass on lavapipe; clippy -D warnings and fmt --check clean.
