# arch-321-pending-core

Goal: plan 2026-11-23-arch-client-additions Task 3 (#321, arch D50): pending transactions in the WASM core.

## Status
- 3.1 tests (`crates/fin-wasm/tests/pending.rs`, 12 incl. the review-fix ones) red, then green.
- 3.2 `core/pending.rs`, `core/session.rs` delegation, bindings: done.
- 3.3 wasm build + budget: not yet run.
- 3.4 spec notes (media §4.1/§12, arch §6.6): not yet.
- 3.5 verify: not yet.

## Next step
- Spec notes; wasm build; clippy; t0.mjs; gates.

## Blockers/questions
- `propose_on_partial_branch_refused`: pending until gates-plan Task 6 (`Session::writable()` is a stub that always allows).

## Last verification
- `cargo test -p fin-wasm --test pending`: 12 passed.
