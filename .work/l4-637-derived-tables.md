# l4-637-derived-tables

## Goal
#637's last point: an additive DB step's derived tables go stale while an older binary
writes; the newer binary must rebuild them on reopen (arch D39).

## Status
- Mechanism and tests committed: `fin-store` `derived_stale` (triggers mark, open rebuilds).
- No such table exists yet (every DB step is breaking), so the registry is empty.

## Next step
- Coordinator review, then merge into sp4c-edit-breadth.

## Blockers/questions
- None.

## Last verification
- See the latest commit message.
