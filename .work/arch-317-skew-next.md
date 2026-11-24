# arch-317-skew-next

## Goal
Plan `2026-11-23-arch-client-gates.md` Task 4 (#317, arch D49/D39): fin-core features
`test-skew-additive` / `test-skew-breaking` (a synthetic 9 → 10 step, op `skew.probe`, member
`skewProbe`), `scripts/build-skew-next.mjs`, gate `scripts/check-skew-features.mjs`.

## Status
Implemented; spec note in sub-project 4 spec §4.9.5.

## Next step
Lane review, then merge into the integration branch; Task 6 runs the real skew-next build.

## Blockers/questions
- None.

## Last verification
2026-11-24: fin-core tests no feature 1414/0, additive 1391/0, breaking 1387/0; clippy -D warnings x3 clean; both features refused; script tests 11/11; gates 55/56 (fin-workers test clippy: pre-existing #656/#649).
