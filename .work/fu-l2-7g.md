# fu-l2-7g

## Goal
Fix #503 (7G Task 10 review residuals) and #396 (fin note: no empty file or folder outside the workspace).

## Status
- sp4c-edit-breadth merged in (451416788). Codex review blockers B1–B3 and should-fixes a–c done (5d0d0a46e..f47c2ef4b).
- B1: workspace-link refusal returned only after reach (`afterReach`); paths refused as sent (`shown`).
- B2: fin-probe walks a created file's folder by handle from the root on every platform; notes root at the project folder.
- B3: registry records each project's real path + identity at open (`rootOf`); a replaced folder is `projectReplaced`.

## Next step
- Review, then merge into sp4c-edit-breadth; close #503 and #396 citing the merge commit.

## Blockers/questions
- Windows run owed: `cargo test -p fin-probe` (create tests, incl. workspace_junction_between_mkdir_and_write_writes_nothing_outside), `placed_by_copy_not_link` (#503), vitest agent-note/agent-note-race/project-file-link/chain-asset-paths on Windows.

## Last verification
- Linux: cargo test -p fin-probe (110), clippy -p fin-probe all-targets (linux + windows-gnu), fin-node build + build:test, cli_note (FIN_REQUIRE_SERVER=1, 6), vitest 16 targeted files (184; hooks-chain needs the `fin` binary built first), tsc, check-file-size, gates (53 passed).
