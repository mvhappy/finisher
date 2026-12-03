# sp8j-t12-sec (#886, #889: 8J Tasks 12 and 15, land branch)

## Goal
- Task 12 (#886): sessions record role and saved-prompt id and hash; a session's role is pinned at start (agent 0025 `roleSnapshot`), fails closed when its pack is gone, and resume reports `roleChanged` with `pinned`.
- Task 15 (#889): `content` conformance profile in `fin-plugin-test`, `examples/plugins/agent-content/`, fork scenario.

## Status
- Merged with sp4c-edit-breadth (P0 T10: `@finisher/agents` pack, `agentContent`, `PromptRoleOf`); verification in progress.

## Next step
- Codex re-check of the review fixes, then land.

## Last verification
- Pending on the merged tree.
