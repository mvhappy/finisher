# fu-874-followups

Goal: #874 judge decisions (c15478): (1) no bundled Codex in install/build, schema-based drift; (2) macOS admin trust exception, tightened, with ACL checks.

Status: (1) and (2) done; spec 7 §4.5, §4.6, §25.4 amended; merged with sp4c-edit-breadth at b12c4e4b1.

Next step: lane c: land-check on a Linux host (lavapipe); not submitted to the land queue.

Blockers/questions: land-check on this Mac is not green for host reasons: FIN_GPU=software has no adapter here (726 GPU_UNAVAILABLE lines: media/look/render tests), plus eval harness/codex.test.ts (8) and fin-node jobhost perJobGrants, both failing on base sources too; host_unix qos_nice_applied (land-check runs under nice); agent-scope-marker failed under load, passes alone on base and branch.

Last verification: land-check b12c4e4b1: gates, clippy, builds, wasm, gate tests, doc tests, fin-node/fin-fetch/fin-registry/fin-codecs, plugin conformance ok; rust tests and vitest fail as above. Targeted vitest 193 passed/2 skipped; codex-backed suites 176 passed; typecheck clean; gates 62/62.
