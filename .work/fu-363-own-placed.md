# fu-363-own-placed

Goal: #363 owner decision 2026-11-26 (option 2): on sync/network storage the orphan matte sweep reclaims only mattes this server placed (record in meta `placedMattes`, written by `Engine.placeMatte` before placement).

Status: implemented, tests green on Linux; not landed (base sp4c-edit-breadth).

Next step: review, then merge into sp4c-edit-breadth; close #363 citing the merge commit.

Blockers/questions: none.

Last verification (Linux): fin-store file_refs 33/33, placed_mattes 6/6; fin-node media_matte_sweep (test-hooks) 26/26; cargo test -p fin-node pass; clippy -D warnings fin-store+fin-node with/without test-hooks clean; fmt clean; finisherd typecheck clean; vitest media-matte-sweep + media-matte + media-kinds-pin 59/59; gates 57/57. Windows/macOS not run.
