# fu-eval-oracle-flake (#1051)
Goal: eval check.test.ts oracle/null test no longer fails under load (finisherd start wait).
Status: review fix: eval start limit (10 min, FIN_EVAL_START_TIMEOUT_MS); lib refuses a bad E2E_START_TIMEOUT_MS.
Next step: 3 loaded runs, eval vitest, full gates; then the lane submits.
Blockers/questions: none.
Last verification: 10/10 loaded runs pass (48 burners, heavy quota, load 30-50); eval vitest 252 pass; eval tsc ok; gates all 63 passed.
