# fu-l2-668-gc

Goal: #668 items: handle-relative scan, incremental committedPaths (+ review blocker), lock scope, catalogued size check, emptied folders, gc card not rememberable.
Status: all done and pushed; awaiting review and merge into the integration branch.
Next step: merge; on merge, #668 keeps only: deleted session's folder (D) and the hard-wired approval policy (owner), SVG/Lottie 16 MiB post-probe for catalogued files, Windows runs.
Blockers/questions: D and the approval policy are the owner's.
Owed: Windows runtime of the new scan and folder removal, and `gc_reparse_point_not_followed`, to #689.
Last verification: cargo test fin-probe 134 / fin-node ok; clippy -D warnings fin-probe (linux + windows-gnu), fin-node (test-hooks); fmt; vitest 11 files 212 passed + exports-pin; tsc finisherd + contracts; gates 56 passed.
