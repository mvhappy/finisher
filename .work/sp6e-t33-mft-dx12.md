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
- See the push of 2026-11-28 after the review fixes (report).
