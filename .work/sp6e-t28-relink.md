# sp6e-t28-relink: item.relink (6E Task 28, OD2d; #824, lane l3)

## Goal
fin-core op item.relink {item, asset} with inverse and policy checks, schema 13->14 (bump in its own commit), goldens, skew pin, generated types; then (parent) wire media.refresh {action: relink} and fin asset refresh --relink.

## Status
- Op reviewed, gap tests added (graphic/nested refusal in every mode, REMOVED beside asset.remove and item.delete).
- Schema 14 step: pins re-blessed (newer_format, tx_via, schema8_db), regen, SDK public-api entry, skew pin at integration's last schema-13 commit.
- Review fixes: split touches the item's `asset` (relink beside a split is SAME_PARAM), image item relinks image<->svg, interaction tests (tests/item_relink_concurrent.rs).
- B1 (owner 2026-11-28, option a): relink no longer checks the source range; plan OD2d note updated.

## Next step
- Parent: wire media.refresh relink and fin asset refresh --relink; review; land; close #824.

## Blockers/questions
- None. fin-store lease_branch_folder flakes under load (#859, not this branch).

## Last verification
- B1 + review fixes: cargo test -p fin-core (151 targets pass), clippy -p fin-core (and fin) --all-targets -D warnings clean, pnpm regen clean.
- c94af83fc: fin-core, fin-wasm, fin-errors, clippy, regen, gates (59) pass. fin-store: only #859 flake.
