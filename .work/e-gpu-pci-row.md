# e-gpu-pci-row: Linux worker sandbox grants a render node's own PCI device dir

## Goal
- A confined media worker on a real Linux GPU uses it (Mesa ANV listed no device: PCI sysfs attrs refused). Own land entry (orch 2026-12-04, #833 22922).

## Status
- 71c6f1471: devices() adds each renderD node's canonical PCI device dir, read-only; unit + host tests; spec 6/7 notes.
- Security review running (t3code, gemini-4-carbon high). Lane b asked (22940).

## Next step
1. Fix review findings (or record rejections in the land description).
2. Verify on worker2 (UHD 630): fin-sandbox lib tests from the rebuilt binary; row 2 reel caps gpu shows UHD 630, software:false.
3. Full gates on a build host (heavy), then `land submit --lane e`.

## Blockers/questions
- None.

## Last verification
- 2026-12-05 00:00 CET worker2: Landlock ruleset around vulkaninfo: GPU dir only -> UHD 630 listed (none -> llvmpipe only). No cargo build/test yet.
