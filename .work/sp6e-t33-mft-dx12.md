# sp6e-t33-mft-dx12 (6E Task 33, #825)

## Goal
Vendor MFTs and Microsoft's AVC DX12 encoder (`mf-dx12`, class `gpu`) for Windows exports
after the per-machine quality check; MF exports signal the derived H.264 level and keep the
peak within it (plan 6E Task 33).

## Status
- Linux: done and green (backend row, finisherd check of mf-hw and mf-dx12, gates).
- Windows (AMD RDNA4 bench, driver 32.0.32029.2010): hardware rows still fail; see blockers.

## Next step
- Owner decides the blockers below; then iterate on the Windows bench.

## Blockers/questions
- AMD MFT opens only with a D3D11 device manager set first (done here, dGPU); in the
  proxy/export tests it still fails to open (Quality/CQP rate modes untested with the device).
- mf-dx12 opens but its in-band SPS has VUI colour its pre-stream header lacks
  (`configChanged`), even with the colour attributes left out: needs a primer frame (as
  VideoToolbox) or a VUI-tolerant record check. Design choice for the owner.
- mf-ms ignores PeakConstrainedVBR on grain (±32 at 12 Mb/s: 262 Mbit in one second;
  same as unconstrained; MaxQP 51 no effect): the HRD row fails for the software MFT.

## Last verification
- Linux: `pnpm gates` all 59 passed; vitest media-encoder-quality 21/21; fin-media policy.
- Windows: mf_encode 2/13, media_render_t5 windows_h264 7/9 (hardware rows skip), probe_mf 2/4.
