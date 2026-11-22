# sp7h-c: 7H Task 9 (Claude Code runner) and Task 13 (CI e2e)

## Goal
Plan 7H Tasks 9 and 13 landed as one unit on sp4c-edit-breadth (#168; #403). Stream L2 (#370).

## Status
- Integration merged; start refusal now scored infra (0855f5462); `pnpm eval report --root` (e09c6cf21)
- Open: 429 through fake-claude needs a fake-claude result-error field (Rust, crates/fin-agent-fakes)
- Open: a server crash during agent.session.start is SERVER_CRASHED without afterSession (ledger counted it)

## Next step
Full set on this head; Codex review; land; close #403.

## Blockers/questions
- none

## Last verification
- eval vitest (no-build config) drive-start 6/6, cli 13/13; tsc clean; real-server suites not yet run
