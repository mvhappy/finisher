# sp6e-t28-relink: item.relink (6E Task 28, OD2d; #824, lane l3)

## Goal
fin-core op item.relink {item, asset} with inverse and policy checks, schema 13->14 (bump in its own last commit), goldens incl. fin-wasm fonts.json, skew pin, generated types; then wire media.refresh {action: relink} and fin asset refresh --relink.

## Status
- 1f4eb3d3c: the op (child, not yet reviewed).
- Last commit: schema 14 step, unfinished (child stopped mid cargo test -p fin-core by the owner's load emergency).

## Next step
On a machine other than olhapi-t3code: finish the schema step (regen, re-bless goldens, skew pin, version-pinned tests), cargo test fin-core/fin-store/fin-wasm/fin/fin-errors, clippy, gates; review on claudeAgent_claude_oleh; wire relink; land; tasks done 824.
- Merge integration (49 behind) first; check whether another lane took schema 14.

## Blockers/questions
Home DNS down and no heavy work on olhapi-t3code (owner, emergency): push and resume when told.

## Last verification
None on this branch yet.
