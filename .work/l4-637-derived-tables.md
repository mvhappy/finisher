# l4-637-derived-tables

## Goal
#637's last point: an additive DB step's derived tables go stale while an older binary
writes. Coordinator decision: record the rule (spec D39 *Design*) and a forcing assert; no
mechanism until the first additive DB step with a derived table.

## Status
- Mechanism removed (copy in git-ignored archive/); D39 rule, §6.6 wording, migrations
  docs and the all-breaking assert message committed.

## Next step
- Coordinator review, then merge into sp4c-edit-breadth.

## Blockers/questions
- None.

## Last verification
- 2026-11-26: cargo test -p fin-store --lib migrations (4), --test migrations (32),
  --test schema8_db --test integration_rebuild (13) passed; clippy -p fin-store
  (--all-targets and lib) -D warnings clean.
