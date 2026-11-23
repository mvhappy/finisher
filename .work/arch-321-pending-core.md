# arch-321-pending-core

Goal: plan 2026-11-23-arch-client-additions Task 3 (#321, arch D50): pending transactions in the WASM core.

## Status
- 3.1–3.4 done; 3.5 targeted checks green (see below). Awaiting Codex review, then merge.

## Next step
- Codex review of this branch; fix blockers; re-check; merge into sp4c-edit-breadth.

## Blockers/questions
- `propose_on_partial_branch_refused`: pending until gates-plan Task 6 (`Session::writable()` is a stub that always allows).

## Last verification
- `cargo test -p fin-wasm`: 41 passed, 1 ignored (pending suite 12 passed).
- `cargo clippy -p fin-wasm --all-targets -- -D warnings`: clean.
- `node scripts/build-wasm.mjs`: main 9650389 B (budget 12582912), worklet 597803 B.
- `node crates/fin-wasm/tests/node/t0.mjs`: 0 fail.
- `node scripts/gates.mjs`: 49 of 50; `check-clippy-config` fails on integration too (#510's fin-node test files missing from clippy-allow.json).
