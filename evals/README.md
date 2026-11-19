# Evals

The eval harness's tasks and fixtures (sub-project 7H). `pnpm eval` runs them; the scorers live in
`crates/fin-eval` and the runner in `packages/eval`.

This folder is a placeholder until the harness lands:

- `evals/fixtures.json`, the fixture manifest with each item's licence (plan 7H Task 2);
- `evals/tasks/<id>/task.json`, one directory per eval task (Tasks 11 and 12).

No media is committed. Results are written under `archive/evals/` (git-ignored). The full guide, on
writing a task and reading a report, is written by Task 14.
