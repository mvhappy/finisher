# sp6e-t33-mft-dx12 (6E Task 33, #825)

## Goal
Vendor MFTs and Microsoft's AVC DX12 encoder (`mf-dx12`, class `gpu`) for Windows exports
after the per-machine quality check; an H.264 export never signals a level its stream breaks
(the judge's ruling of 2026-11-28: measured at the mux with `fin_codecs::fit::Measure`).

## Status
- Re-checks of e9887ebe5 and 7a44c1154 done; approved to land with the interim fail rule.
- mf-dx12: proxies and the quality check only until the owner rules; exports keep mf-ms.
- mf-ms fits High 4.0 on ±8 grain (bench): first IDR 2.13 Mbit, worst second 52.8 Mbit.
- mf-hw (AMD dGPU, driver 32.0.32029): gives no output; its open fails in 3 s (primer).

## Next step
- Owner: re-signal the smallest fitting level instead of failing (recommended), or keep
  failing; then change EXPORT_HELD_BACK accordingly.

## Blockers/questions
- The owner decision above (spec 6 §6.1, plan Task 33 note).

## Last verification
- Windows at 3785757b1 (FIN_REQUIRE_PLATFORM_CODECS=1): mf_encode 16/16, media_render_t5
  windows_h264 10/10, probe_mf 4/4, policy 10/10, platform 1/1, release checks w/o testing;
  later commits not run there (mf_encode's length size read from the record).
- Linux at 9beb18ea7 (sp4c with 6E Task 28 merged, fin-node rebuilt): fin-codecs/media/errors/workers tests, no-testing checks, clippy,
  gates 59/59, vitest media-encoder-quality 21/21: all pass.
