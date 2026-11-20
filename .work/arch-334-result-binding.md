# arch-334-result-binding

- Goal: #334, the built-in loop's rebuild binds each tool result to its own call (by stored callId), so a provider id reused across replies keeps each result.
- Status: fix + tests in `builtin/loop-history.ts`, `test/agent-builtin-images.test.ts`; design decided (plan Task 2); spec note under §3 Resume.
- Next step: full set, Codex review, land.
- Blockers/questions: none.
- Last verification: history/loop/compaction tests 85/85.
