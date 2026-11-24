# md1-363-matte-sweep

Goal: #363 phase 1 (Rust only): orphan matte sweep at project open. fin-store `file_refs.rs` +
`tick.rs` soleWriterEpoch, fin-node `media/matte_sweep*.rs` + `Engine.sweepMattes`, the JS
binding. Phase 2 (finisherd wiring) waits for arch-d40-schema9, arch-309-undo-person,
arch-309-rollback-person to land.

Status: fin-store half committed with review fixes (B1/B2/S5). fin-node half in review fixes
(S1 Windows age, S2 Windows handle ops, S3 min-age floor, S6 re-stat order, more tests).

Next step: commit the fin-node half and the clippy-allow entry; run gates with
CARGO_TARGET_DIR set; push.

Blockers/questions:
- Owner: bootstrap of the chain on a database without the key still trusts a first
  acquisition that shows no other writer (lease.json and segments not synced yet). Stricter:
  start only when this server created the project (existing projects then never sweep).
- Phase 2 must run the sweep under the matte hook's per-project turn: a replayed hook that
  reuses an existing orphan (placeContentOnce, created: false) leaves its times unchanged.
- Windows branch of matte_sweep_fs.rs is never compiled here.

Last verification: cargo test -p fin-store -p fin-node: 1236 passed (before review fixes);
fin-store file_refs 22 passed after them.
