# fu-607-rider-optionals

Goal: issue #607, the five optional findings of the generator and transition rider reviews.

Status: all five items done; ready for review and merge into sp4c-edit-breadth.
- Base moved after this branch forked (merge-base dec4939ae); it merges clean.

Next step: review, then merge into sp4c-edit-breadth; close #607 citing the merge.

Blockers/questions: none.

Last verification (on dec4939ae + this branch):
- cargo test -p fin-core: 1443 passed, 0 failed.
- cargo test -p fin-workers: 577 passed, 0 failed.
- cargo clippy -p fin-core -p fin-workers --all-targets -D warnings: clean.
- node scripts/gates.mjs: 54 of 55; check-typecheck fails on exports-pin (#696, base).
