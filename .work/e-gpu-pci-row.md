# e-gpu-pci-row: Linux worker sandbox grants a render node's own PCI device dir

## Goal
- A confined media worker on a real Linux GPU uses it (Mesa ANV listed no device: PCI sysfs attrs refused). Own land entry (orch 2026-12-04, #833 22922).

## Status
- 71c6f1471: devices() adds each renderD node's canonical PCI device dir, read-only; unit + host tests; spec 6/7 notes.
- Reviews: lane b approve (22951; dir rule kept, threat note + link test in 5fde9de46). gemini-4-carbon approve with changes: B1/B2/O1/O2 fixed in 32e353a67; O3/O4 not taken (reasons in that commit; put them in the land description).

## Next step
1. pc-worker child builds e-823-measure 32e353a67 (clippy + gpu lib tests first). Verify on worker2 (UHD 630): fin-sandbox lib tests from the rebuilt binary; row 2 reel caps gpu shows UHD 630, software:false.
2. Full gates on a build host (heavy), then `land submit --lane e`.

## Blockers/questions
- None.

## Last verification
- 2026-12-05 01:40 CET pc-worker (child) at 32e353a67: clippy -p fin-sandbox --all-targets -D warnings clean; cargo test -p fin-sandbox --lib linux::gpu 7 passed. Host test vacuous there (no render node): worker2 run of the lib test binary pending.
- 2026-12-05 00:00 CET worker2: Landlock ruleset around vulkaninfo: GPU dir only -> UHD 630 listed.
