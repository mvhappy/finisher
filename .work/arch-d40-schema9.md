# arch-d40-schema9

Status: batch 1 done (Codex re-review pending); batch 2 Tasks 5-7 committed (81f8c6caa, c1c819b94, 6507b68dd; media.folder.map on the wire after it).
Next step: batch 1 review fixes; batch 2 review; then batch 3 (Tasks 8-12).
Blockers/questions: Task 8 boundary waits on owner answer to D1 stream riders (D41 seenRev, D44 subject/stack, D47 generator/transition) and m0012 numbering vs U2 stage 2.
Open: Task 3 gaps - streams/tx.get serve decoded tx not stored JSON (pt 6); fin-wasm has no floor; additive derived tables stale under older writer.
Goal: model step 8 -> 9 (arch D39 #298, D40 #301, #302): step classes, unknown members kept, asset identity/location, content-identity cache keys, client-op upcaster step.
Last verification: media.folder.map wiring - vitest media-*, library/, control, device-roots, diagnostics*, chain, protocol, agent-command-of, plugins-scopes, contracts index/scopes 65 files 887 ok; cargo test fin-core, fin --bin fin, fin-node roots ok; clippy fin-core/fin/fin-node ok; finisherd typecheck ok; gates 49/50 (url advisory, #504).
Open: partial::mark replays newer rows on cold load (cost); no end-to-end compaction preservation test.
Open: asset-url.test.ts 'FileHandle closed during GC' unhandled errors also on base (issue after landing).
Open: media.folder.map has no console verb (owner calls it raw; relink UI is not this plan's) and writes no audit row (library.add does).
Open: asset.probe passes no roots to VettedOriginals (wiring.ts sets folders, not roots) - Task 9 wires it with the location answer.
