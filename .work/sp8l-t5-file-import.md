# sp8l-t5-file-import (#938, 8L Task 5)

## Goal
Import commits as a command's transaction: `commit-tx.ts` extracted from `command-run.ts`, Decision 5 in `plugins/files/run.ts` (import half), tests `plugin-file-import.test.ts`.

## Status
- Done: extraction (2fb2209a7); import run and handler (321da72d2); review round 1 fixes (9bfbfa95e); round 2 fixes (a2ab55a93); round 3 (f82de090b); round 4 (ffaffa82e); round 5 (5fbdbab84); round 6 (4125bab1f); round 7 (f3650beb5); round 9 (d23ac9985); merged sp8l-t4-file-kind (#877 egress): commit-tx carries `authorized`; imports carry the call's egress decision.
- Not wired: `makeFileRun` is registered with `fileKind({directions})` and served by `plugin.file.run` in Task 7 (wiring.ts, rpc.ts).

## Next step
- Owner submits to land. Task 7/8: `plugin.file.run` passes the chain's decision (`authorizationIn`, `spendGrant`) as `decided`; `plugin.file` joins the egress kind sets (`egressAdmission` CALL_KINDS, `program.ts` AGENT_CALL_KINDS with its entry).

## Blockers/questions
- None. Pre-existing flakes seen: #1027 (qos-promote), #1053 (warm-review; fails alone on integration 44690e119 too).
- Round-8 finding 3 rejected here (engine-wide terminal-write recovery, outside this diff): #1055.
- Round-9 finding 2 rejected (no issue): `writing` precedes tx.commit's workspace `realpath` checks, but every tx.commit caller (plugin.command.run included) runs that unbounded pre-store filesystem work; a hung project mount blocks any commit.

## Last verification
- After the #877 merge (load 7-26): finisherd tsc pass; vitest plugin-file-import, plugin-file-kind, plugins-command*, agent-rules-plugin-egress*, test/jobs: 42 files, 525 pass, 4 fail (#1027, #1053, isolation-attempts at load 26: 4/4 alone; own fixture fixed, 198/198 on rerun); cargo test -p fin-errors pass; gates.mjs (66) pass.
