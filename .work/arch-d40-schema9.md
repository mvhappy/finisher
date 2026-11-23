# arch-d40-schema9

Goal: model step 8 -> 9 (arch D39 #298, D40 #301, #302): step classes, unknown members kept, asset identity/location, content-identity cache keys, client-op upcaster step.
Status: batches 1-2 fixes in Codex re-review; Task 8 done; Task 9 Rust half committed uncompiled (worker1 disk under 25 GB), continued on pc-worker-ubuntu.
Next step: compile and test Task 9 Rust half (fin-workers tests still unfixed), then the finisherd half (roots to napi calls, setRoots, probe location/contentHash), Tasks 10-12.
Blockers/questions: none. Owner 2026-11-23 (#298): Q1 all four riders (Tx.seenRev; Tx.subject/stack; generator item; open transition kind+params) join the breaking 8 -> 9 step; Q2 schema 9 keeps m0012, U2 renumbers to m0013/m0014.
Open: Task 9 must make build: fin-node (media/{asset_job,matte_job,inputs,listen,facts}.rs, fonts/scan.rs, tests render_facts/render_prepare, examples/commit_overhead), fin (probed.rs, commands/{asset,asset_update}.rs, backend_tests.rs), fin-store-xhost (ops.rs), fin-workers tests, fin-compositor tests/graphic.rs, fin-probe tests/media.rs, fin-wasm tests/session.rs, then finisherd/packages (static list, not compiler-checked: disk under 25 GB stopped the workspace check).
Open: Task 8.3 (fin-node plugin_calls: tx stamped 8 marker.add applies, asset.add is PLUGIN_TX_INVALID with the step's error) not written; fin-node does not build until Task 9.
Open: Task 3 pt 6 rest - follow stream (StoreEvent::Applied / ImportReport.applied) and fin-node OpsSince (Store::ops_since) still carry decoded txs: make them ServedTx with Task 9 (fin-node, xhost consumers); fin CLI must read served JSON with unknown ops.
Open: Task 3 gaps - fin-wasm has no floor; additive derived tables stale under older writer.
Open: partial::mark replays newer rows on cold load, and a partial head reloads on another connection's write (cost); no end-to-end compaction preservation test; no end-to-end recovery case with a refused later branch (write_tests covers the rollback).
Open: asset-url.test.ts 'FileHandle closed during GC' unhandled errors also on base (issue after landing).
Open: media.folder.map has no console verb (owner calls it raw; relink UI is not this plan's) and writes no audit row (library.add does).
Open: asset.probe passes no roots to VettedOriginals (wiring.ts sets folders, not roots) - Task 9 wires it with the location answer.
Last verification: batch 1 third review fixes - cargo test -p fin-core -p fin-store 2127 passed (FIN_SKIP_SERVER_TESTS=1); clippy fin-core/fin-store --all-targets -D warnings ok; fmt ok; check-file-size, check-commit-messages, check-generated-types ok; full gates not run (workspace build broken until Task 9).
Open: riders by lane C (pc-worker): branch 1 arch-303-seen-rev-field (fin-core only) -> A1 merges, then fixes Tx literals outside fin-core; branches 2-4 (undo-person, transition-kinds, generator-member) cut after Task 9 Rust is green. Task 8 stays open until all four are merged.
Open: rider file split agreed 2026-11-23 (sent to lane C thread); A1 adds rider-member INVALID_FORMAT checks to record_v8 from lane C shapes and commits lane C Task 8 plan wording; lane C writes plugin features/SDK schema-9 entry incl. asset.hash/location/contentHash/AssetLocation/AssetRoot.
Open: batch 1 Codex re-review 3 hit the usage limit mid-run (found 2 possible snapshot-change reuse paths); rerun after 19:34 CET with batch 2 re-review round 3.
