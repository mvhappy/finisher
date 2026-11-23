# arch-321-pending-rebase

Goal: plan 2026-11-23-arch-client-additions Task 4 (#321, arch D50): pending txs rebased over
foreign commits (concat construction, spike comment on #321), refusals, bounds.

Status: implemented and tested natively (pending, pending_rebase, pending_props green).

Next step:
- Spec notes (media §12, control-plane §9, arch §6.6), concat wording.
- Verify: fin-errors tests, clippy, fmt, build-wasm, node t0, gates.

Blockers/questions: none.

Last verification: cargo test -p fin-wasm --test pending --test pending_rebase --test pending_props --lib: ok.
