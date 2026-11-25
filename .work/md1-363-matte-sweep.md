# md1-363-matte-sweep

Goal: #363 orphan matte sweep at project open. Phase 1 (Rust: fin-store `file_refs.rs`,
fin-node `media/matte_sweep*.rs`, `Engine.sweepMattes`) and phase 2 (finisherd wiring:
`media/matte-sweep.ts`, `media/matte-turn.ts`, registry `locked`, `media/wiring.ts` onOpened).

Status: phase 2 wired; review fixes in (chain bootstrap only on local storage or a created
database, in-memory break, Windows POSIX delete and no-follow journal, leftover probes,
spec residuals). Not landed.

Next step: re-review the fixes, then land on integration (closes #363).

Blockers/questions:
- Windows branch of matte_sweep_fs.rs is type-checked and clippy-clean only standalone (a
  scratch crate on windows-sys); the full fin-node Windows check needs mingw gcc (aws-lc-sys).
  Never run on Windows.

Last verification: cargo test fin-store, fin-node passed; media_matte_sweep (test-hooks) 16
passed; clippy -D warnings clean (also test-hooks); fmt ok; finisherd typecheck ok; vitest
media-matte-sweep/media-matte/projects 67 passed; gates 57/57.
