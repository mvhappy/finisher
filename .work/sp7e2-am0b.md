# sp7e2-am0b handoff

Goal: fix the two should-fixes from merging AM-0 with Batch M (`d89a6e6d`), then run the full Linux set at the final head.

Status:
- S-A open: `pathRuleHit` ignores remembered allows, so a remembered path-rule ask still asks.
- S-B open: a bare `ask tool:X` card carries the bare name, which can never be remembered.
- Nits open: unrememberable-case docs (provider-requests, spec 7); `tool:Bash(*x*)` in the B-1 timing test.

Next step: red tests in `agent-harness-ask.test.ts`, then the fixes in `rules.ts`, `path-rules.ts`, `permissions.ts`.

Blockers/questions: none.

Last verification: none yet at this head (AM-0's own set passed at 6f90a708).
