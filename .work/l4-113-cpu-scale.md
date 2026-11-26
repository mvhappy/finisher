# l4-113-cpu-scale

## Goal
Issue #113 decision 3: CPU scale + NV12 for software adapters (lavapipe, WARP), exact 2:1
8-bit SDR 4:2:0 only, every other shape on the GPU path, gated against the reference at T1.

## Status
- `scale/cpu.rs` (qualifies, half_nv12[_threads]) and the dispatch in `Compositor::scale_nv12`
  (`scales_on_cpu`, `set_cpu_scale`) are in; tests in `tests/scale_cpu.rs` (+ `scale_cpu/gpu.rs`).

## Next step
- Owner review; land into sp4c-edit-breadth.

## Blockers/questions
- Rotation, non-square pixels and a display size are refused per the brief, though
  `scale_nv12` ignores all three (coded orientation): owner may allow them.

## Last verification
- 2026-11-26: `cargo test -p fin-compositor` (FIN_GPU=software, lavapipe) all pass; clippy
  -D warnings and fmt --check clean. Max |Δ| 1 vs reference. 1080p→540: CPU 4.3 ms (1 thread),
  1.3 ms (4), 1.0 ms (6); lavapipe GPU path 22.7 ms; reference 59 ms.
