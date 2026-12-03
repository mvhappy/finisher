# sp8i-t11b-forbid

## Goal
8I Tasks 11b (a person's per-project hook stop, warm stop, typed-back id; `managed` `forbid.plugins` without a project) and 11c (`managed` `forbid.kinds`), one branch.

## Status
- 11b: committed (see git log).
- 11c: not started.

## Next step
- 11c: `kindForbidden` in `customise/enablement.ts`; apply at commands, content (styles, templates, @local too), media.templates, analyzers, fonts, agent pack content (roles, prompts, skills), hooks; `plugin.project.list` `narrowedBy {by: managed, kind}`.

## Blockers/questions
- none

## Last verification
- pure vitest (archive config): 176 pass, 1 native-only failure (pre-existing); plugins-project-hooks 14/14 with a fin-node stub (archive/vitest.t11b.config.ts).
- tsc finisherd + contracts, biome, private-door, principal-kind, file-size, test-waits, registries, envelopes, flaky-quarantine: pass.
- Linux: cargo (fin-errors projectId Option), check-generated-types, plugins-project-hooks.test.ts, plugins-project-offer.test.ts, media-templates.test.ts, console tests.
