# fu-688-seen-reads-7b

## Goal
Seen-rev Task 7b (arch D41, #688): `fin look`, `fin listen`, `fin log` and `fin fonts ls`
answer their rev and move the read cursor, as 7a did for the other reads.

## Status
Built; review findings fixed (look answers the rev its job drew; look/listen jobs keyed by the
branch generation; a server naming no rev marks nothing). Not merged.

## Next step
Re-review the fixes; on merge, set the merge SHA in plan Task 7's status line and the sp7 §19 row.

## Blockers/questions
- none

## Last verification
2026-11-27: vitest media-look, -look-kind, -listen, -held-frames, -wire-names, -held-deadline,
-adapter-pin, -table-memory, budgets, contracts rpc-results 130/130 (lavapipe, GPU path ran);
cargo cli_seen 24, cli_seen_live 5, cli_log 5, cli_output_schema 12, fin --bins seen 13;
fin-media lib + no_host_paths; fin-workers media_look 33; clippy fin, fin-media, fin-workers;
pnpm regen; node scripts/gates.mjs 57/57.
