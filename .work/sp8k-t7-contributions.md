# sp8k-t7-contributions (8K Task 7, #917)

Goal: plugin.ui.contributions, the client's surface kinds (hello `ui`), every ui.* kind but ui.panels consumable.

Status:
- Stacked on sp8i-t11a-project-enablement (merged through 7f2ebf471) and integration (sp4c-edit-breadth after T8). 11a's migration is plugins 0014 here; the chain follows `PLUGINS_MIGRATIONS`.
- Payload is `{projectId}` (planned `branch?` dropped, as-built note says why); people only (`only: "people"` + handler check).
- Codex review: 7 findings fixed (dd6af08b8); re-check's 3 fixed (7fad69d57).
- Bench (t3code, 7fad69d57): cold median 19.00 ms / p95 45.54 ms; first ask 1.10 ms; kept 0.02 ms (budget 50).

Next step:
- After 11a lands: merge it, full `pnpm gates` + clippy + land-plan test once on t3code, then submit.

Blockers/questions:
- Submit (`land submit --lane a --task 917 --skip-check`) only after 11a lands (lane a says when).

Last verification: 7fad69d57 on t3code: plugin-ui-contributions vitest 14/14, bench ok. f4f343daf: cargo test -p fin-plugin-api (no-fail-fast) ok, clippy -p fin-plugin-api --all-targets -D warnings ok; dd6af08b8: tsc finisherd/contracts ok, vitest 7 files/105 tests ok.
