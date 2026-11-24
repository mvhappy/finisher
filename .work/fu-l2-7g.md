# fu-l2-7g

## Goal
Fix #503 (7G Task 10 review residuals) and #396 (fin note: no empty file or folder outside the workspace).

## Status
- #503 done: workspaceLink refusal needs the rule's scopes and reach; indexed place folder must name the project.
- #396 done on Linux: `mkdirBeneath` (handle-anchored folders) replaces `mkdirSafe` in notes; Windows `create_in`/`mkdir_in` create relative to the folder handle (`NtCreateFile` RootDirectory).

## Next step
- Review, then merge into sp4c-edit-breadth; close #503 and #396 citing the merge commit.

## Blockers/questions
- Windows run needed: `cargo test -p fin-probe` (create tests), `placed_by_copy_not_link` (#503), fin note tests on Windows.

## Last verification
- Linux: cargo test/clippy -p fin-probe, windows-gnu check+clippy -p fin-probe, cli_note (FIN_REQUIRE_SERVER=1), vitest chain-asset-paths/asset-place/agent-note/agent-note-race and fin-node exports, tsc, gates (53 passed).
- asset-place source_mutated_during_copy times out at 5 s on this loaded host, with or without this branch; passes with --testTimeout=60000.
