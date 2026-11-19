# arch-310-plugin-data-key (#310, arch D53)

Goal: plugin data keyed by plugin + project + holder (owner / session-<root> / cred-<kind>-<id>), not by a rights hash. Plan: docs/superpowers/plans/2026-11-19-arch-plugins.md Task 1.

Status: implemented (plugin-data.ts, grants.rs root, store purge, migration at register, specs); targeted tests green.

Next step: full set (cargo test --workspace, pnpm test, gates, e2e), then Codex review.

Parked-file edits: apps/finisherd/src/plugins/host/processes.ts (sp7g-d9-model, sp6e-j touch only PLUGIN_HOST_API): call-site edits only.

Blockers/questions: none.

Last verification: vitest apps/finisherd/test/plugins- + console (342, 2 skipped) green; cargo test fin-sandbox grants, fin-registry store green; tsc clean.
