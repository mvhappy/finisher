# arch-d40-schema9

Goal: model step 8 -> 9 (arch D39 #298, D40 #301, #302): step classes, unknown members kept, asset identity/location, content-identity cache keys, client-op upcaster step.
Status: batch 1 done, third Codex review's blockers fixed (re-review pending); batch 2 Tasks 5-7 committed; batch 3 Task 8 done (362df349e split, 348247e8f model/ops, b37e22e70 step to 9, 25f84dcac m0012). Workspace outside fin-core/fin-store does not build until Task 9.
Next step: Task 9 (consumers of the path), then Tasks 10-12; batch 1 re-review; batch 2 review.
Blockers/questions: D1 stream riders (D41 seenRev, D44 subject/stack, D47 generator/transition) wait on the owner; they join the same 8 -> 9 step (record_v8 keeps Tx handling literal). m0012 vs U2 stage 2 numbering is the owner's call.
Open: Task 9 must make build: fin-node (media/{asset_job,matte_job,inputs,listen,facts}.rs, fonts/scan.rs, tests render_facts/render_prepare, examples/commit_overhead), fin (probed.rs, commands/{asset,asset_update}.rs, backend_tests.rs), fin-store-xhost (ops.rs), fin-workers tests, fin-compositor tests/graphic.rs, fin-probe tests/media.rs, fin-wasm tests/session.rs, then finisherd/packages (static list, not compiler-checked: disk under 25 GB stopped the workspace check).
Open: Task 8.3 (fin-node plugin_calls: tx stamped 8 marker.add applies, asset.add is PLUGIN_TX_INVALID with the step's error) not written; fin-node does not build until Task 9.
Open: Task 3 pt 6 rest - follow stream (StoreEvent::Applied / ImportReport.applied) and fin-node OpsSince (Store::ops_since) still carry decoded txs: make them ServedTx with Task 9 (fin-node, xhost consumers); fin CLI must read served JSON with unknown ops.
Open: Task 3 gaps - fin-wasm has no floor; additive derived tables stale under older writer.
Open: partial::mark replays newer rows on cold load, and a partial head reloads on another connection's write (cost); no end-to-end compaction preservation test; no end-to-end recovery case with a refused later branch (write_tests covers the rollback).
Open: asset-url.test.ts 'FileHandle closed during GC' unhandled errors also on base (issue after landing).
Open: media.folder.map has no console verb (owner calls it raw; relink UI is not this plan's) and writes no audit row (library.add does).
Open: asset.probe passes no roots to VettedOriginals (wiring.ts sets folders, not roots) - Task 9 wires it with the location answer.
Last verification: batch 1 third review fixes - cargo test -p fin-core -p fin-store 2127 passed (FIN_SKIP_SERVER_TESTS=1); clippy fin-core/fin-store --all-targets -D warnings ok; fmt ok; check-file-size, check-commit-messages, check-generated-types ok; full gates not run (workspace build broken until Task 9).
