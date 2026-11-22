# sp7h-c: 7H Task 9 (Claude Code runner) and Task 13 (CI e2e)

## Goal
Plan 7H Tasks 9 and 13 landed as one unit on sp4c-edit-breadth (#168; #403). Stream L2 (#370).

## Status
- Review fixes in: sign-in re-read on the run server before each start, Windows fixture/e2e, leak grep, preflight cleanup
- Open: 429 through fake-claude needs a fake-claude result-error field (Rust, crates/fin-agent-fakes)
- Open: a server crash during agent.session.start is SERVER_CRASHED without afterSession (ledger counted it)
- Open: `auth status` is cached 30 s server-side (detect.ts AUTH_TTL_MS): a switch inside that window passes the pre-start re-check; the cost guard after scoring still stops the run
- Open: on Windows `pnpm eval clean` of a killed run stops no server (nothing is outside archive/); the e2e stops it itself
- Open: agent-claude-shell bash_cannot_answer_approval flaked once under load (child crashed: "Node.js v24..." parsed as JSON)

## Next step
Full set on this head; Codex review; land; close #403.

## Blockers/questions
- none

## Last verification
- vitest packages/eval 180/180; tsc packages/eval clean; check-file-size ok
- e2e eval scenario passes (default TMPDIR and a 41-byte TMPDIR); Windows paths not run
