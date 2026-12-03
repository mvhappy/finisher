# sp8i-t11b-forbid

## Goal
8I Tasks 11b (a person's per-project hook stop, warm stop, typed-back id; `managed` `forbid.plugins` without a project) and 11c (`managed` `forbid.kinds`), one branch.

## Status
- 11b, 11c: committed and pushed; awaiting the Linux run.

## Next step
- Linux: cargo (fin-errors `projectId`/`kind` optional), `check-generated-types`, the native tests below; fix what fails in `fix(…)` commits.

## Blockers/questions
- none

## Last verification
- pure vitest (archive config): 184 pass, 1 native-only failure (pre-existing, local_pack_styles_served_by_content_get).
- plugins-project-hooks.test.ts: 15/15 with a fin-node stub (archive/vitest.t11b.config.ts); its real run is Linux.
- tsc finisherd + contracts, biome, private-door, principal-kind, file-size, test-waits, registries, envelopes, flaky-quarantine, commit-messages: pass.
- Linux to run: plugins-project-hooks, plugins-project-offer, media-templates, customise-local-packs, console-plugin, plugins-hooks*, agent tests over pack content; cargo test -p fin-errors; pnpm gates.
