# Evals

The eval harness's tasks and fixtures (sub-project 7H). `pnpm eval` runs them; the scorers live in
`crates/fin-eval` and the runner in `packages/eval`.

- `evals/fixtures.json`: the fixture manifest, each item with its licence (only permissive ones).
- `evals/tasks/<id>/task.json` and `README.md`: one folder per eval task.

No media is committed. Results are written under `archive/evals/` (git-ignored).

## Writing a task (short version)

- Setup lines are `fin` argv run on a fresh project. `["--generate", "<kind>", "<path>"]` writes
  generated media into the project first (`mp4:<s>`, `wav:<s>`, `dotlottie`, `png`); a leading
  `["--label", "<name>", ...]` names the transaction that line commits.
- `catches` names the one failure mode the task exists to catch; no two tasks share one.
- The `oracle` is a scripted solution (`fin` argv lines). It must pass every required check, and
  the null solution (no edits) must fail at least one: `pnpm eval check --task <id>` proves both
  on the fake harness, with `fin-eval check-task` and the fixture gate. It needs `fin`,
  `fin-eval` and fin-node's test-hooks build (`pnpm --filter @finisher/fin-node build:test`).
- The README says what the task wants, its `catches` line, and why each check is there.

The full guide, on writing a task and reading a report, is written by plan 7H Task 14.
