# arch-321-pending-core

Goal: plan 2026-11-23-arch-client-additions Task 3 (#321, arch D50): pending transactions in the WASM core.

## Status
- 3.1–3.5 done; second review's fixes 1–7, 9 and `proposedRev` done (plan "Review fixes (second review)").

## Next step
- Re-review of the fixes; then merge into sp4c-edit-breadth.

## Open (become issues at merge)
- Naming a pending entity inside a parameter path segment (`effects.<fx>.<param>`): being designed; bare speculative ids there are refused for now.
- `set_measurer`/`set_fonts` do not recompute the pending queue (speculative state keeps the old measure).
- Schema-1 normalize parity for proposals.
- Generated JSON schemas for `Event`, `Row`, `SendForm`, `Proposed` (Task 5).

## Blockers/questions
- `propose_on_partial_branch_refused`: ignored placeholder until gates-plan Task 6 (`Session::writable()` is a stub that always allows).

## Last verification
- `cargo test -p fin-wasm`: 52 passed, 2 ignored (pending suite 23 passed, 1 ignored).
- `cargo clippy -p fin-wasm --all-targets -- -D warnings`: clean; `cargo fmt -p fin-wasm --check`: clean.
- `node scripts/build-wasm.mjs`: main 9688966 B (budget 12582912), worklet 600063 B.
- `node crates/fin-wasm/tests/node/t0.mjs`: 6 pass, 0 fail (incl. `pending_json_contract`).
- `node scripts/gates.mjs`: 49 of 50; `check-clippy-config` fails on integration too (fin-node analysis test files missing from clippy-allow.json).
