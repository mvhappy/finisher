# sp8j-t9-pack-roles — 8J Task 9, roles consumable from packs (#883)

## Goal
Roles from packs by qualified id; §4.4 steps 5 and 6 for roles; the `role` layer by the
session's recorded id; `kind:roles` in HOST_FEATURES; `packRole` in fin-node.

## Status
- Stacked on T8 1a88c71d3, T4b eb267b9ec, final T7 2f12e1be2 and #877 05960e503; T8's `spawn_name()` takes spawn.roles.
- Manifest-backed `PackContent` (`manifestPackContent`, `plugin-pack-content.ts`) wired at start;
  fin-node `packAgentContent(dir)` reads a plugin's listed roles; `main.ts` runs `checkPackContent`.
- `roles` in `ContributesSchema`.

- Codex review blockers fixed: agent-origin start view, link-free reader, fail-closed cache, id mismatch.

- Codex re-check: cache baseline race fixed (fingerprint before and after the read; fail closed).
- Rejected: root symlink and read-time swap in LinkFreeDirFiles (the root is the host's installed
  row; a writer inside the pack during a read can already write any content there); the
  hooks-session.test.ts:306 sleep (integration's, another lane's `wall-clock`, outside this diff).

## Next step
- Re-review; land after #877, #878, #881 and #882 (merge each in as it lands).

## Blockers/questions
- None.

## Last verification
- macOS: agent-packs-startup 2/2 (fails ROLE_UNKNOWN with no reader wired); agent role, session,
  rule, saved-prompt, critic, rpc, tools, subagent, guide suites 360 pass, 3 skipped (maxWorkers 4).
- fin-node agent-content + exports-pin pass; cargo test -p fin-plugin-api pass; typecheck, regen
  clean, gates 62/62.
