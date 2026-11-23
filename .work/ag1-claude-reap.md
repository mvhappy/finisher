# ag1-claude-reap

## Goal
Issues #390 (Claude Code Bash input-validation errors carry no mark) and #395 (interrupt reap
when the CLI exits without a result; session.ts at 600 lines; fake Bash interrupt nits).

## Status
- session.ts split: options, timings and RequestPort in claude/session-options.ts.
- #395: the exited handler acts on a pending reap (`#reapStopped`), notices before `exited`.
- Fake: `onSigint`/`onInterrupt: "exitWithoutResult"`; the shell is stopped before its
  `user-rejected` result; a SIGINT after stdin's end is seen at once.
- Review fixes: the fake's Bash tests `exec` their workload and kill leftovers (Drop guard);
  observed `interruptSteps`/`stdinEof` are the order and EOF seams; Windows limit worded.
- #390: no structural mark in what is vendored of 2.1.321; residual in claude/auto.ts docs;
  the stop message says "Claude Code reported a <tool> call Finisher did not approve".

## Next step
- Merge review, then land into integration; close #390 (as residual, TODO 7D Task 18) and #395.

## Blockers/questions
- #390 needs a live 2.1.321 recording of an InputValidationError (7D Task 18) to find a mark.

## Last verification
- vitest (scratch config): agent-claude-session, agent-claude-map, agent-claude-auto: all pass.
- cargo test -p fin-agent-fakes: 143 pass, no `sleep` left (also after a forced failure);
  clippy -D warnings clean. Workload cleanup: pidfd on Linux, start-time check elsewhere.
- tsc -p apps/finisherd; gates: file-size, cloud-imports, commit-messages, rust-fmt,
  module-escapes, agent-spawn, ci-tests, test-hooks: ok.
