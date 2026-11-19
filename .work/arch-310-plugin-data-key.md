# arch-310-plugin-data-key (#310, arch D53)

Goal: plugin data keyed by plugin + project + holder (owner / session-<root> / cred-<kind>-<id>), not by a rights hash. Plan: docs/superpowers/plans/2026-11-19-arch-plugins.md Task 1.

Status: plan written; Fable design review done (all six points decided, BUILD, no owner escalation).

Next step: failing tests (plugins-data.test.ts, grants_data_tests.rs, store purge), then implement.

Parked-file edits: apps/finisherd/src/plugins/host/processes.ts (sp7g-d9-model, sp6e-j touch only PLUGIN_HOST_API): call-site edits only.

Blockers/questions: none.

Last verification: none yet.
