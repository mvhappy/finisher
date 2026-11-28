# sp6e-t33-mft-dx12 (6E Task 33, #825)

## Goal
Vendor MFTs and Microsoft's AVC DX12 encoder (`mf-dx12`, class `gpu`) for Windows exports
after the per-machine quality check; an MF export never signals a level its stream breaks
(the judge's ruling of 2026-11-28: measured with `fin_codecs::fit`).

## Status
- mf-dx12: opens (D3D11 device first), record from a primer, T5 and quality check pass.
- mf-hw (AMD dGPU, driver 32.0.32029): gives no output; its open fails in 3 s (primer).
- Level check built; interim: a breaking export fails `ENCODE_FAILED {reason: level}`.

## Next step
- Owner: re-signal the smallest fitting level instead of failing (recommended), or keep failing.

## Blockers/questions
- The owner decision above (spec 6 §6.1, plan Task 33 note).

## Last verification
- See the latest commit's Windows and Linux runs (report of 2026-11-28).
