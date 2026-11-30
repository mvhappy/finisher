# fu-874-followups

Goal: #874 judge decisions (c15478): (1) no bundled Codex in install/build, schema-based drift; (2) macOS admin trust exception, tightened, with ACL checks.

Status: (1) and (2) done; the 5 blockers of the reviews of f8ae69812 and ec8451e37 fixed (held-folder schema reader, reachability classifier with duplicate-key groups, schema-position normalisation, identity with ctime checked before exec, one-descriptor native macOS ACL read); merged with sp4c-edit-breadth.

Next step: lane c: land-check on a Linux host (lavapipe); not submitted to the land queue.

Blockers/questions: land-check is not run on this Mac (no software GPU adapter: FIN_GPU=software fails the media tests here).

Last verification: targeted vitest (15 agent files + fin-node exports-pin) 316 passed/2 skipped; check-codex-protocol 10/10, codex-pin 16/16; fin-node clippy -D warnings clean; finisherd typecheck clean; gates 62/62.
