# md1-363-matte-sweep

Goal: #363 orphan matte sweep at project open. Phase 1 (Rust: fin-store `file_refs.rs`,
fin-node `media/matte_sweep*.rs`, `Engine.sweepMattes`) and phase 2 (finisherd wiring:
`media/matte-sweep.ts`, `media/matte-turn.ts`, registry `locked`, `media/wiring.ts` onOpened).

Status: phase 2 wired and tested; merged with sp4c-edit-breadth. Not landed.

Next step: review of phase 2, then land on integration (closes #363).

Blockers/questions:
- Owner: bootstrap of the chain on a database without the key still trusts a first
  acquisition that shows no other writer (lease.json and segments not synced yet). Stricter:
  start only when this server created the project (existing projects then never sweep).
- Windows branch of matte_sweep_fs.rs is never compiled here.

Last verification: cargo test fin-store+fin-node 1512 passed; media_matte_sweep (test-hooks) 15
passed; clippy -D warnings clean (also test-hooks); fmt ok; finisherd typecheck ok; vitest
media-matte-sweep 9, media-matte/projects/hash-fill/legacy-relink 77 passed; gates 57/57.
