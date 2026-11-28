# sp6e-t33-mft-dx12 (6E Task 33, #825)

## Goal
Vendor MFTs and Microsoft's AVC DX12 encoder (`mf-dx12`, class `gpu`) for Windows exports
after the per-machine quality check; an H.264 export never signals a level its stream breaks
(the judge's ruling of 2026-11-28: measured at the mux with `fin_codecs::fit::Measure`).

## Status
- Review of c172d230a: B1, B2 and findings 1 to 5 fixed in the branch.
- mf-dx12: opens (D3D11 device first), record from a primer, T5 and quality check pass.
- mf-hw (AMD dGPU, driver 32.0.32029): gives no output; its open fails in 3 s (primer).
- Level check at the mux for every H.264 export (MF and VideoToolbox); interim: fail.

## Next step
- Owner: re-signal the smallest fitting level instead of failing (recommended), or keep failing.
- macOS: `export_on_heavy_grain_fits_the_level_hrd` (apple_encode) still to run (lane a or e).

## Blockers/questions
- The owner decision above (spec 6 §6.1, plan Task 33 note).

## Last verification
- Windows (FIN_REQUIRE_PLATFORM_CODECS=1): release check w/o testing, policy, codecs lib mf::,
  mf_encode 16/16, probe_mf 4/4, media_render_t5 windows_h264 10/10, platform 1/1.
- Linux: fin-codecs/fin-media/fin-errors (only base export_severity_6d fails), no-testing
  checks, workspace clippy, gates 59/59, vitest media-encoder-quality 21/21.
