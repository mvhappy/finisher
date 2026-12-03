# sp8j-t10-pack-prompts (#884, 8J Task 10: saved prompts from packs)

## Goal
A pack's saved prompt runs by `@pub/pack:name`; a bundled pack's also by short name (bundle tier); a registry or dev pack's never by short name. Content comes through the `PackContent` seam.

## Status
- Stacked on T9 (`sp8j-t9-pack-roles`: T8 1a88c71d3, T4b eb267b9ec, final T7 2f12e1be2, final #877 9bd2cf958). The manifest-backed reader lists prompts too.
- A pack prompt runs with its own pack's role (`RoleCatalogue.promptRoleOf`, `SavedPrompts.roleRefOf`).
- One `Viewer` type (pack-content.ts) for roles and prompts. Bundle-name check runs in `checkPackContent`.
- Assembly (`checkBundleNames`) refuses duplicate prompt or role names.

- Codex review blocker 4 fixed: a bundled entry is checked as a package path before any join.

## Next step
- Re-review; land after T9 (#883) and #877, #878, #881, #882.

## Blockers/questions
- None.

## Last verification
- macOS: agent-packs-startup 3/3 (prompt test fails with no reader wired); agent role, session, rule,
  saved-prompt, critic, rpc, tools, subagent, guide, bundled suites 379 pass, 1 skipped (maxWorkers 4).
- bundle-native-plugins.test.mjs 9/9; fin-node agent-content pass; cargo test -p fin-plugin-api pass;
  typecheck, regen clean, gates 62/62.
