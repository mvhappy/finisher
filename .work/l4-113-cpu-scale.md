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
- 2026-11-26 (bdaa7cb61): `FIN_REQUIRE_GPU=1 FIN_GPU=software cargo test -p fin-compositor`
  (lavapipe): 25 binaries, 315 passed; clippy -D warnings, fmt --check clean. Max |Δ| 1.
- Bench on a quiet host (ee8d2db27): CPU 1.34 ms at 4 threads, dispatched 1.51 ms, lavapipe
  22.5 ms. Re-run after bdaa7cb61 only under load 6 (other agents' builds): 4-thread 4.3-4.6,
  dispatched 5.4-5.6 ms; a quiet re-run is still open.
