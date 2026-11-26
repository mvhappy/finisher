# fu-l2-fingerprint-reach

Goal: #684 owner decision 2026-11-26 — one shared `fingerprintReach` (apps/finisherd/src/analysis/reach.ts) gates cross-project analysis cache hits on server evidence (vetted probe, reachable library row, live file match).

Status: reach module, rpc.ts get/status, handler-ctx wiring, tests (analysis-rpc-reach, adopt e2e, fin analysis_seed), spec §3.6 note, 8C plan amendment written.

Next step: media-hash-fill test (build:test), cargo test -p fin --test analysis_seed, gates, land.

Blockers/questions: none.

Last verification: tsc ok; vitest analysis-rpc*, analysis-api, handlers-assembly, media-vetted 60/60; cargo fmt ok. Review (Opus) fixed: live check contained to real root.
