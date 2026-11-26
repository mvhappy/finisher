# fu-363-own-placed

Goal: #363 owner decision 2026-11-26 (option 2): on sync/network storage the orphan matte sweep reclaims only mattes this server placed (record in meta `placedMattes`, written by `Engine.placeMatte` before placement).

Status: implemented, tests green on Linux; not landed (base sp4c-edit-breadth).

Next step: review, then merge into sp4c-edit-breadth; close #363 citing the merge commit.



Blocker (base, not this diff): gates check-worker-spawn fails on crates/fin-workers/src/test_alone.rs from 7882b90e3 (#364), identical on sp4c-edit-breadth.

Last verification (Linux, review 2 + base merge): fin-store file_refs 33/33, placed_mattes 9/9, history 10/10, server_id 25/25; fin-node media_matte_sweep (test-hooks) 35/35; cargo test -p fin-node 337 pass; clippy -D warnings with/without test-hooks clean; fmt clean; finisherd typecheck clean; vitest media-matte-sweep + media-matte + media-kinds-pin 60/60; gates 56/57 (check-worker-spawn, base). Windows/macOS not run.
