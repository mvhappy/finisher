# sp6e-t33-mft-dx12 (6E Task 33, #825)

## Goal
Vendor MFTs and Microsoft's AVC DX12 encoder (`mf-dx12`, class `gpu`) for Windows exports
after the per-machine quality check; MF exports signal the derived H.264 level and keep the
peak within it (plan 6E Task 33; as-built note under the task).

## Status
- Linux green; Windows green but the export peak row (owner decision pending).
- mf-dx12: opens (D3D11 device first), record from a primer, T5 and quality check pass.
- mf-hw (AMD dGPU, driver 32.0.32029): does not encode; its open fails in 3 s (primer).

## Next step
- Owner: decide the export peak row (mf-ms and mf-dx12 exceed the peak on ±32 grain).

## Blockers/questions
- Export peak: worst second on ±32 grain at 12 Mb/s (peak 18 Mb/s): mf-ms 262 Mbit in
  every rate mode tried, mf-dx12 63.1 Mbit. Test unchanged, fails until decided.
- AMD dGPU MFT gives no output with this driver (every input variant tried).

## Last verification
- Windows: mf_encode 13/14 (peak row), media_render_t5 windows_h264 9/9, probe_mf 4/4,
  policy, codecs lib mf::, media_render_platform: PASS.
- Linux: pnpm gates, fin-media policy, vitest media-encoder-quality (rerun on the head).
