# md1-363-matte-sweep

Goal: #363 orphan matte sweep at project open. Phase 1 (Rust: fin-store `file_refs.rs`,
fin-node `media/matte_sweep*.rs`, `Engine.sweepMattes`) and phase 2 (finisherd wiring:
`media/matte-sweep.ts`, `media/matte-turn.ts`, registry `locked`, `media/wiring.ts` onOpened).

Status: phase 2 wired; review fixes in, and re-review fixes (process-wide chain break keyed
by project id, `storageNotLocal` doubt on non-local storage, epoch 0 only in a fresh
folder). Not landed.

Next step: re-review the re-review fixes, then land on integration (closes #363).

Blockers/questions:
- Windows branch of matte_sweep_fs.rs is type-checked and clippy-clean only standalone (a
  scratch crate on windows-sys); the full fin-node Windows check needs mingw gcc (aws-lc-sys).
  Never run on Windows.

Last verification: cargo test fin-store, fin-node 1521 passed; media_matte_sweep (test-hooks)
17 passed; clippy -D warnings clean (also test-hooks); fmt ok; finisherd typecheck ok; vitest
media-matte-sweep/media-matte/projects 67 passed; gates 57/57.
