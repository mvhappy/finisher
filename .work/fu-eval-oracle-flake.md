# fu-eval-oracle-flake (#1051)
Goal: eval check.test.ts oracle/null test no longer fails under load (finisherd start wait).
Status: review fix: eval start limit (10 min, FIN_EVAL_START_TIMEOUT_MS); lib refuses a bad E2E_START_TIMEOUT_MS.
Next step: lane submits; close #1051 after the merge.
Blockers/questions: none.
Last verification: f87e11180: 3/3 loaded runs pass; eval vitest 254 pass; eval tsc ok; gates all 63 passed.
