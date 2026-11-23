# arch-321-pending-rebase

Goal: plan 2026-11-23-arch-client-additions Task 4 (#321, arch D50): pending txs rebased over
foreign commits (concat construction, spike comment on #321), refusals, bounds.

Status: implemented, tested, spec notes written; ready for review (Codex review after Task 4
per the plan's batch 2).

Next step:
- Review; merge into sp4c-edit-breadth (merge commit deletes this file).

Open items (become issues at merge):
- A record of a pending tx that is not the head (sent by an earlier connection) is excised
  and replayed as foreign; its dependants are dropped (NOT_FOUND) rather than kept.
- The resolution fallback (head mispredicted) mirrors the inverse with the record only when
  their ops are equal; otherwise a successor naming its entity may get a false REMOVED.
- No propose while the queue is held (sent tx unpredicted): INVALID_REQUEST.

Blockers/questions: none.

Last verification: cargo test -p fin-wasm (all), -p fin-errors; clippy fin-wasm+fin-errors
-D warnings; fmt --check; build-wasm (main 10.3 MB); node t0 6/6; gates 53/53.
