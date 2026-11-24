# arch-317-skew-next

## Goal
Plan `2026-11-23-arch-client-gates.md` Task 4 (#317, arch D49/D39): fin-core features
`test-skew-additive` / `test-skew-breaking` (one synthetic step past `REAL_SCHEMA_VERSION`,
10 → 11 today; op `skew.probe`, member `skewProbe`), `scripts/build-skew-next.mjs`, gate
`scripts/check-skew-features.mjs`.

## Status
Implemented; merged with the integration branch at schema 10 (#316). The synthetic version is
derived (`REAL_SCHEMA_VERSION + 1`), so the next real bump changes only `REAL_SCHEMA_VERSION`.
Spec note in sub-project 4 spec §4.9.5.

## Next step
Lane review, then merge into the integration branch; Task 6 runs the real skew-next build.

## Blockers/questions
- None.

## Last verification
2026-11-24 (after the merge): fin-core tests no feature 1441/0, additive 1425/0, breaking
1418/0 (1 ignored each); clippy -D warnings x3 clean; both features refused; script tests 6/6;
gates 55/56 before the merge commit (check-skew-pin: the pin is integration's, not yet an ancestor; rerun after).
