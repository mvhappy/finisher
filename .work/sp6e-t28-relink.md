# sp6e-t28-relink

Goal: fin-core client op `item.relink {item, asset}` (6E Task 28, OD2d) with model schema 13 → 14.

Status: op, registration, tests written; schema 13 → 14 bump in progress (its own last commit).

Next step: finish the bump checklist (b798f322e as the model): steps, client_ops_v13, m0018,
goldens, skew pin, fixtures, `pnpm regen`; then the verification list.

Blockers/questions:
- 6E Task 28's relink after a `tooShort` refusal: `item.relink` refuses a clip past the new
  asset's end (policy, INVALID_RANGE), so the parent must trim first or the owner decides.

Last verification: `cargo test -p fin-core --test item_relink` 11/11.
