# fu-eval-oracle-flake (#1051)
Goal: eval check.test.ts oracle/null test no longer fails under load (finisherd start wait).
Status: done; ready for the lane to submit (fix in scripts/e2e/lib.mjs, test server-ready.test.ts).
Next step: lane submits; close #1051 after the merge.
Blockers/questions: none.
Last verification: 10/10 loaded runs pass (48 burners, heavy quota, load 30-50); eval vitest 252 pass; eval tsc ok; gates all 63 passed.
