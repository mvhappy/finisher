# l4-979-d3d11va-safety

Goal: fix #979 (D3D11VA unsafe layer: read_staging uninit bytes, create_array count truncation, VP9 recheck, retry deadline, begin/submit/end and config index at the device boundary).
Status: all fixes + review follow-ups committed (head 76ce65dce); PC run passed at 4e…(pre-review); review fixes need one PC rerun.
Next step: PC rerun (waiting for p3b's go); worker2 child: Linux tests, clippy (linux + windows-gnu), fmt; gates at merged tip; delete this file; land submit.
Blockers/questions: none.
Last verification: PC (MSVC, AMD GPU, FIN_REQUIRE_D3D11VA=1): lib 71, d3d11va_decode 15, d3d11va_device 23, dxva_fill 14 pass; PC clippy -D warnings clean.
