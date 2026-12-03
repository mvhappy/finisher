# sp8k-t7-contributions (8K Task 7, #917)

Goal: plugin.ui.contributions, the client's surface kinds (hello `ui`), every ui.* kind but ui.panels consumable.

Status:
- Stacked on sp8i-t11a-project-enablement (merged through 7f2ebf471) and integration (sp4c-edit-breadth after T8). 11a's migration is plugins 0014 here; the chain follows `PLUGINS_MIGRATIONS`.
- Payload is `{projectId}` (planned `branch?` dropped, as-built note says why); people only (`only: "people"` + handler check).
- Codex review: 7 findings fixed (dd6af08b8); re-check running.
- Bench (t3code): cold median 10.58 ms / p95 50.01 ms; first ask 0.68 ms; kept 0.01 ms (budget 50).

Next step:
- Fix or reject the re-check's findings.
- After 11a lands: merge it, full `pnpm gates` + clippy + land-plan test once on t3code, then submit.

Blockers/questions:
- Submit (`land submit --lane a --task 917 --skip-check`) only after 11a lands (lane a says when).

Last verification: f4f343daf on t3code: cargo test -p fin-plugin-api (no-fail-fast) ok, clippy -p fin-plugin-api --all-targets -D warnings ok; dd6af08b8: tsc finisherd/contracts ok, vitest 7 files/105 tests ok.
