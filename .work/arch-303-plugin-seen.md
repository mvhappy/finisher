# arch-303-plugin-seen

## Goal
Arch D41 seen-rev plan Task 5 (#303): a plugin command's commit carries its invoker's
`seenRev`, pinned by the host at invoke. Stacked on `arch-303-read-cursors` (Task 4).

## Status
- Done and verified: `PluginCommandRunRequest.seenRev` (fin-plugin-api, regenerated
  core types, contracts), `HostCommit.seen` pinned beside the snapshot, chain stamps from it.

## Next step
- Review both branches; merge `arch-303-read-cursors` then this into `sp4c-edit-breadth`.

## Blockers/questions
- Nothing reaches the store yet (`STORE_TAKES_SEEN_REV` false, see Task 4's notes): the
  `conflict` outcome for a seen-rev refusal and its details pass-through wait for schema 9
  + Task 3 (details need a field on the generated `PluginCommandRunResult`).
- Task 4's handoff items still hold (receipt key per process; MCP rows never purged).

## Last verification
- vitest plugins-commands*, chain-seen, read-cursors, agent-session*, contracts: 27 files,
  211 pass, 2 todo; finisherd typecheck clean; `cargo test -p fin-plugin-api` pass;
  clippy fin-plugin-api + fin -D warnings clean; gates 54/54.
