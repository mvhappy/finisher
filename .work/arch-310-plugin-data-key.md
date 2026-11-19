# arch-310-plugin-data-key (#310, arch D53)

Goal: plugin data keyed by plugin + project + holder (owner / session-<root> / cred-<kind>-<id>), not by a rights hash. Plan: docs/superpowers/plans/2026-11-19-arch-plugins.md Task 1.

Status: implemented; five Codex rounds fixed; Fable switched removal to start-only (plan Task 1); review 6 running. Follow-up #336 (disk until restart).

Next step: full set r2 (cargo, pnpm, gates; logs outside the checkout), e2e, review 3, then land.
Note: run heavy commands as `flock -o <lock>`: without -o the lock fd leaks into children (fin-workers family_test sees fd 3).

Parked-file edits: apps/finisherd/src/plugins/host/processes.ts (sp7g-d9-model, sp6e-j touch only PLUGIN_HOST_API): call-site edits only; apps/finisherd/src/main.ts (sp6f-int): one line, `credentials` passed to makePluginHost; scripts/e2e/plugin-code.mjs (u2-s1 edits lines 123-133): step 6 only, the tree's pluginData now survives a child's start.

Blockers/questions: none.

Last verification: vitest apps/finisherd/test/plugins- (275) green after re-review fixes; earlier plugins- + console (342, 2 skipped) green; cargo test fin-sandbox grants, fin-registry store green; tsc clean.
