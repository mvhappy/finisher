# sp6e-t28-relink: item.relink (6E Task 28, OD2d; #824, lane l3)

## Goal
fin-core op item.relink {item, asset} with inverse and policy checks, schema 13->14 (bump in its own commit), goldens, skew pin, generated types; then (parent) wire media.refresh {action: relink} and fin asset refresh --relink.

## Status
- Op reviewed, gap tests added (graphic/nested refusal in every mode, REMOVED beside asset.remove and item.delete).
- Schema 14 step: pins re-blessed (newer_format, tx_via, schema8_db), regen, SDK public-api entry, skew pin at integration's last schema-13 commit.

## Next step
- Finish verification: fin-store/fin-wasm/fin/fin-plugin-sdk tests, fin-errors, clippy, regen check, gates, wasm size; commit and push.
- Parent: wire media.refresh relink and fin asset refresh --relink; review; land; close #824.

## Blockers/questions
- None. fin-store lease_branch_folder flakes under load (#859, not this branch).

## Last verification
- cargo test -p fin-core: pass except tx_via hash (re-pinned since).
