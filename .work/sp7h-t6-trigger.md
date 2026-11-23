# sp7h-t6-trigger

## Goal
Gitea #402, plan 7H Task 6: `trigger: eval` and the `eval {runId, taskId, variant}` tag on
sessions (contracts, agent migration 0014, start refusal for non-people, journal), then
`EVAL_TAG_SUPPORTED=true` in packages/eval.

## Status
Implemented and tested (feature commits abcb8f875, 18ffe4902); integration merged; Codex review pending.

## Next step
Codex review, targeted checks on the merge, land with `merge: sp7h-t6-trigger (#402) into sp4c-edit-breadth`; close #402.

## Blockers/questions
- The kind check (console/local only) predates arch D53 (scopes, not kinds); move it behind a named predicate when D53 is built.

## Last verification
- 2026-11-23, on merge 4f4fd7286: vitest agent-eval-tag/journal-review/store/trust/runtime, control, packages/eval
  drive, packages/contracts 203 passed (drive.test needs `cargo build -p fin-eval` first); tsc ok; gates 52/52.
- Codex review (codex_o) pending: its limit resets 2026-11-24 00:34.
