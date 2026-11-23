# arch-d40-schema9

Status: batch 1 done (Codex re-review pending); batch 2 Tasks 5-6 committed (81f8c6caa, c1c819b94), Task 7 in progress.
Next step: batch 1 review fixes; then batch 2 (Tasks 5-7).
Blockers/questions: Task 8 boundary waits on owner answer to D1 stream riders (D41 seenRev, D44 subject/stack, D47 generator/transition) and m0012 numbering vs U2 stage 2.
Open: Task 3 gaps - streams/tx.get serve decoded tx not stored JSON (pt 6); fin-wasm has no floor; additive derived tables stale under older writer.
Goal: model step 8 -> 9 (arch D39 #298, D40 #301, #302): step classes, unknown members kept, asset identity/location, content-identity cache keys, client-op upcaster step.
Last verification: 413b41b8c - cargo test -p fin-core -p fin-store -p fin ok (FIN_SKIP_SERVER_TESTS=1); clippy core/store/node/fin/wasm ok; gates 49/50 (url advisory, #504).
Open: partial::mark replays newer rows on cold load (cost); no end-to-end compaction preservation test.
Open: asset-url.test.ts 'FileHandle closed during GC' unhandled errors also on base (issue after landing).
