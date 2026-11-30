# fu-874-followups

Goal: #874 judge decisions (c15478): (1) no bundled Codex in install/build, schema-based drift; (2) macOS admin trust exception, tightened, with ACL checks.

Status: (1) and (2) done; the 5 blockers of the review of f8ae69812 fixed (schema reader, reachability classifier, map-name normalisation, detect-time identity, native macOS ACL reader with typed UUID lookup); merged with sp4c-edit-breadth.

Next step: lane c: land-check on a Linux host (lavapipe); not submitted to the land queue.

Blockers/questions: land-check is not run on this Mac (no software GPU adapter: FIN_GPU=software fails the media tests here).

Last verification: targeted vitest (13 agent files + fin-node exports-pin) 206 passed/2 skipped; check-codex-protocol 9/9, codex-pin 16/16; fin-node clippy -D warnings clean; finisherd typecheck clean; gates 62/62.
