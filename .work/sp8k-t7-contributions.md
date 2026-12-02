# sp8k-t7-contributions (8K Task 7, #917)

Goal: plugin.ui.contributions, the client's surface kinds (hello `ui`), every ui.* kind but ui.panels consumable.

Status:
- Stacked on sp8i-t11a-project-enablement (merged through 7f2ebf471) and integration (sp4c-edit-breadth after T8). 11a's migration is plugins 0014 here; the chain follows `PLUGINS_MIGRATIONS`.
- Payload is `{projectId}` (planned `branch?` dropped, as-built note says why); people only (`only: "people"` + handler check).
- Regen output committed; bench on pc-worker: first ask median 1.09 ms, kept 0.01 ms (budget 50).

Next step:
- Codex review (codex_o gpt-6.2-sol high) running: fix or reject every finding.
- Targeted rerun on the 11a merge (pc-worker, heavy); then full `pnpm gates`, clippy, land-plan test once.

Blockers/questions:
- Submit (`land submit --lane a --task 917 --skip-check`) only after 11a lands (lane a says when).

Last verification: 53a25ccc1 on pc-worker: tsc finisherd/contracts ok; fin-plugin-api manifest test and plugins migration test failed, both fixed in e92d6a783 (rerun pending).
