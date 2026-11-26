# l4-113-cpu-scale

## Goal
Issue #113 decision 3: CPU scale + NV12 for software adapters (lavapipe, WARP), exact 2:1
8-bit SDR 4:2:0 only, every other shape on the GPU path, gated against the reference at T1.

## Status
- `scale/cpu.rs` (qualifies, half_nv12[_threads]) and the dispatch in `Compositor::scale_nv12`
  (`scales_on_cpu`, `set_cpu_scale`) are in; rotation, pixel aspect and display size
  accepted (owner); threads capped at 4; tests in `tests/scale_cpu.rs` (+ `scale_cpu/gpu.rs`).

## Next step
- Owner review; land into sp4c-edit-breadth.

## Blockers/questions
- None.

## Last verification
- 2026-11-26: `cargo test -p fin-compositor` (FIN_GPU=software, lavapipe): 25 binaries, 314
  passed; clippy -D warnings and fmt --check clean. Max |Δ| 1 vs reference. 1080p→540: CPU
  4.4 ms (1 thread), 1.3 ms (4, the cap), dispatched 1.5 ms; lavapipe GPU path 22.5 ms.
