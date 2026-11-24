# md1-363-matte-sweep

Goal: #363 phase 1 (Rust only): orphan matte sweep at project open. fin-store `file_refs.rs` +
`tick.rs` soleWriterEpoch, fin-node `media/matte_sweep*.rs` + `Engine.sweepMattes`, the JS
binding. Phase 2 (finisherd wiring) waits for arch-d40-schema9, arch-309-undo-person,
arch-309-rollback-person to land.

Status: phase 1 done, review findings fixed; waiting for phase 2 go-ahead.

Next step: phase 2 once the three arch branches land (finisherd calls sweepMattes after each
engine load, under the matte hook's per-project turn and the commit lock; MATTE_SWEEP_MIN_AGE_S
= 2 x hook budget; TS tests; sub-project 6 matte paragraph).

Blockers/questions:
- Owner: bootstrap of the chain on a database without the key still trusts a first
  acquisition that shows no other writer (lease.json and segments not synced yet). Stricter:
  start only when this server created the project (existing projects then never sweep).
- Phase 2 must run the sweep under the matte hook's per-project turn: a replayed hook that
  reuses an existing orphan (placeContentOnce, created: false) leaves its times unchanged.
- Windows branch of matte_sweep_fs.rs is never compiled here.

- gates.mjs here lacks node_modules and native submodules (typecheck, envelopes, generated
  types, js-licenses, native-deps, gate clippy fail for that reason); run them where installed.

Last verification: cargo test -p fin-store -p fin-node 1236 passed; media_matte_sweep (test-hooks)
15 passed; clippy -D warnings clean; check-file-size, check-rust-fmt, check-clippy-config pass.
