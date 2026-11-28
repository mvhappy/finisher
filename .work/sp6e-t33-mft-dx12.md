# sp6e-t33-mft-dx12 (6E Task 33, #825)

## Goal
Vendor MFTs and Microsoft's AVC DX12 encoder (`mf-dx12`, class `gpu`) for Windows exports
after the per-machine quality check; an H.264 export never signals a level its stream breaks
(the judge's ruling of 2026-11-28: measured at the mux with `fin_codecs::fit::Measure`).

## Status
- Re-check of e9887ebe5: item A (EXPORT_HELD_BACK = mf-dx12) and B1 to B5 done on Linux.
- mf-dx12: proxies and the quality check only until the owner rules; exports keep mf-ms.
- mf-hw (AMD dGPU, driver 32.0.32029): gives no output; its open fails in 3 s (primer).
- Level check per sample at the mux for every H.264 export; field streams refused; interim: fail.

## Next step
- Windows rows (after l4 pauses): mf_encode (mf-ms ±8 measurement), media_render_t5
  windows_h264 (t5_h264_dx12_held_back_social), probe_mf, policy, platform, release check.
- Record the mf-ms numbers where the plan Task 33 note and spec 6 §6.1 say "owed".
- Owner: re-signal the smallest fitting level instead of failing (recommended), or keep failing.

## Blockers/questions
- The PC is shared with lane l4: the user arranges a pause before any run there.
- The owner decision above (spec 6 §6.1, plan Task 33 note).

## Last verification
- Windows at e9887ebe5: mf_encode 16/16, probe_mf 4/4, media_render_t5 windows_h264 10/10.
- Linux at the re-check: fin-codecs/media/errors/workers tests, no-testing checks, clippy,
  gates 59/59, vitest media-encoder-quality 21/21: all pass.
