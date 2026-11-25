# fu-l2-668-gc

Goal: #668 items 1 (handle-relative workspace scan) and 6 (committedPaths read incrementally).
Status: items 1 and 6 done; awaiting targeted verification and push.
Next step: merge into the integration branch after review; close #668 items 1 and 6 there.
Blockers/questions: none.
Owed: Windows runtime of the new scan (and `gc_reparse_point_not_followed`) to #689.
Last verification: cargo test -p fin-probe 132 passed; clippy -D warnings (linux + windows-gnu); fmt; vitest 5 workspace/asset-place files 92 passed; tsc finisherd; gates.
