# u2s3-t7-ordering
Goal: U2 stage 3 Task 7, the ordering rule per branch, D2 inline pass, export/compaction per branch.
Status: built (1513 fin-store tests pass); Opus review and Fable judgement pending.
Next step: fixes, gates, re-merge integration (Task 10 may land first), land.
Blockers/questions: inline pass check-only (ancestor segments refuse); seed in read_only_for(b); 250 ms retryAfterMs.
Last verification: cargo test -p fin-store --no-fail-fast 1513 pass; clippy, fmt clean.
