# arch-380-review-gates

- Goal: #380 (second part): reviews-authors "two overlapping requests" independent of scheduling.
- Status: cause found (gates go to plans in arrival order; both requests started together, so `second`
  could take g1 and `await first` wait on g2: 7 of 55 runs timed out under load); fix: start the second
  request once the first holds g1.
- Next step: loop under load after the fix, review, land.
- Blockers/questions: none.
- Last verification: before: 7/55 failures (30 s timeout) beside a full cargo test at load 9-20.
