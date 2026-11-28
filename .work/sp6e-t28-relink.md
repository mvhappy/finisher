# sp6e-t28-relink: item.relink (6E Task 28, OD2d; #824, lane l3)

## Goal
fin-core op item.relink {item, asset} with inverse and policy checks, schema 13->14 (bump in its own commit), goldens, skew pin, generated types; then (parent) wire media.refresh {action: relink} and fin asset refresh --relink.

## Status
- item.relink op + schema 14 done and reviewed; review fixes and owner B1 (a: no range check) in.
- Task 28 relink wired: media/relink-op.ts, media.refresh {action: relink} -> relinkedTo, fin asset refresh --relink.

## Next step
Opus re-check (review fixes + wiring); merge integration; full checks + gates; land with Task: #824; tasks done 824.

## Blockers/questions
- None. fin-store lease_branch_folder flakes under load (#859, not this branch).

## Last verification
- B1 + review fixes: cargo test -p fin-core (151 targets pass), clippy -p fin-core (and fin) --all-targets -D warnings clean, pnpm regen clean.
- c94af83fc: fin-core, fin-wasm, fin-errors, clippy, regen, gates (59) pass. fin-store: only #859 flake.
