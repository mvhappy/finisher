# sp7g-d12-drafts
Goal: 7G Task 12, the drafts bin (`workspace.watch` stream), from sp4c-edit-breadth.
Status: built and committed; tests green (see below). Not merged into integration.
Next step: review, then merge into sp4c-edit-breadth (merge commit deletes this file).
Blockers/questions: none.
Last verification: vitest workspace-watch(+server), chain, protocol, protected, contracts, workspace-server; tsc finisherd and contracts; cargo test -p fin-core; gates: only the known disallowed_methods gate fails (#656). agent-command-of `every_rpc_is_named_or_rpc_only` fails on `branch.seen` (integration, not this task).
