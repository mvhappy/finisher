# fu-688-seen-reads-7b

## Goal
Seen-rev Task 7b (arch D41, #688): `fin look`, `fin listen`, `fin log` and `fin fonts ls`
answer their rev and move the read cursor, as 7a did for the other reads.

## Status
Built and verified; not merged. Review, then merge into sp4c-edit-breadth.

## Next step
Review the branch; on merge, set the merge SHA in plan Task 7's status line and the sp7 §19 row.

## Blockers/questions
- `media-listen.test.ts` "released when it fails" fails here (job submitted directly, worker
  test-hooks crash fault); not caused by this branch.

## Last verification
2026-11-26: cli_seen 23, cli_seen_live 5, cli_output_schema 12, cli_log 5, cli_bounded 3,
cli_look_online 9, cli_seen_write 17 pass; fin unit 373/374 (#794 pre-existing); fin-store
store_log_windows; clippy clean; contracts rpc-results; pnpm regen; pnpm gates 57/57.
