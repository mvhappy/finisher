# arch-321-pending-core

Goal: plan 2026-11-23-arch-client-additions Task 3 (#321, arch D50): pending transactions in the WASM core.

## Status
- 3.1 tests (`crates/fin-wasm/tests/pending.rs`, 12 incl. the review-fix ones) red, then green.
- 3.2 `core/pending.rs`, `core/session.rs` delegation, bindings: done.
- 3.3 wasm build + budget: not run (disk 20 GB free < 25 GB; stopped). Bindings never compiled for wasm32 yet.
- 3.4 spec notes (media §4.1/§12, arch §6.6) and lib.rs/session.rs docs: done.
- 3.5 verify: not yet.

## Next step
- When disk >= 25 GB: `node scripts/build-wasm.mjs`, `cargo test -p fin-wasm`, clippy -D warnings, `node crates/fin-wasm/tests/node/t0.mjs`, `node scripts/gates.mjs`.

## Blockers/questions
- Disk below 25 GB on this host (other lanes); builds paused.
- `propose_on_partial_branch_refused`: pending until gates-plan Task 6 (`Session::writable()` is a stub that always allows).

## Last verification
- `cargo test -p fin-wasm --test pending`: 12 passed.
