# p3b-plugin-profiles

Goal: 8L T9 (#942) file profile + example + e2e + docs (done); 8K T13 (#922) ui profile (blocked).

Status: Task A done and verified. Task B not started: 8K T7 (#917) and T8 (#964) are not in the base.

Next step: merge origin/sp4c-edit-breadth when it moves; if kind:ui.* is then in HOST_FEATURES and plugin.ui exists, build Profile::Ui (profiles/ui.rs, tests/profile_ui.rs).

Blockers/questions: Task B needs `plugin.ui.contributions` (#917) and the `plugin.ui` job kind with `ui.render` (#964).

Last verification: profile_file 5/5, fin-plugin-test all, fin-plugin-cli, plugins-budgets, plugins-sdk-e2e, plugin-sdk, `pnpm e2e -- file-commands`, clippy -D warnings, `pnpm gates` 66/66.
