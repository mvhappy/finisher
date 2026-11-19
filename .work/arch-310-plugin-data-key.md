# arch-310-plugin-data-key (#310, arch D53)

Goal: plugin data keyed by plugin + project + holder (owner / session-<root> / cred-<kind>-<id>), not by a rights hash. Plan: docs/superpowers/plans/2026-11-19-arch-plugins.md Task 1.

Status: implemented; Codex review 1: 3 blockers + 2 P2 fixed test-first (plan Task 1 review fixes).

Next step: full set (cargo test --workspace, pnpm test, gates, e2e), then Codex re-review.

Parked-file edits: apps/finisherd/src/plugins/host/processes.ts (sp7g-d9-model, sp6e-j touch only PLUGIN_HOST_API): call-site edits only; apps/finisherd/src/main.ts (sp6f-int): one line, `credentials` passed to makePluginHost.

Blockers/questions: none.

Last verification: vitest apps/finisherd/test/plugins- (273) green after review fixes; earlier plugins- + console (342, 2 skipped) green; cargo test fin-sandbox grants, fin-registry store green; tsc clean.
