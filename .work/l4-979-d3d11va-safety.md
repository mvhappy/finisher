# l4-979-d3d11va-safety

Goal: fix #979 (D3D11VA unsafe layer: read_staging uninit bytes, create_array count truncation, VP9 recheck, retry deadline, begin/submit/end and config index at the device boundary).
Status: portable guard module (d3d11va/guard.rs) + tests written; wiring sys/fake/download/dxva next.
Next step: wire guard into sys/device.rs and the fake; Linux tests; windows-gnu clippy; PC run.
Blockers/questions: none.
Last verification: none yet.
