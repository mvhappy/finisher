# e-gpu-pci-row: Linux worker sandbox grants a render node's own PCI device dir

## Goal
- A confined media worker on a real Linux GPU uses it (Mesa ANV listed no device: PCI sysfs attrs refused). Own land entry (orch 2026-12-04, #833 22922).

## Status
- 71c6f1471: devices() adds each renderD node's canonical PCI device dir, read-only; unit + host tests; spec 6/7 notes.
- Reviews: lane b approve (22951; dir rule kept, threat note + link test in 5fde9de46). gemini-4-carbon approve with changes: B1/B2/O1/O2 fixed in 32e353a67; O3/O4 not taken (reasons in that commit; put them in the land description).

## Next step
1. pc-worker child 'e child: e-gpu-pci-row gates' runs clippy, nextest -p fin-sandbox, pnpm gates, fmt at 723ad67ef (merged with integration). Green -> `land submit --lane e` (description: O3/O4 rejections from 32e353a67).

## Blockers/questions
- None.

## Last verification
- 2026-12-05 02:55 CET worker2 (UHD 630): rel2 sandbox lib test 6/7 at 32e353a67; the failing host test's expectation used component-wise Path::starts_with (fixed e1f1e5e56; grant itself was right). Reel dry run under the worker sandbox: caps gpu UHD 630, vulkan, software:false.
- 2026-12-05 01:40 CET pc-worker (child) at 32e353a67: clippy -p fin-sandbox --all-targets -D warnings clean; cargo test -p fin-sandbox --lib linux::gpu 7 passed. Host test vacuous there (no render node): worker2 run of the lib test binary pending.
- 2026-12-05 00:00 CET worker2: Landlock ruleset around vulkaninfo: GPU dir only -> UHD 630 listed.
