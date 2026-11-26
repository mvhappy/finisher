# fu-783-mirror-delete

## Goal
Fix #783: a mirrored pair's later map j removing what its earlier map i inserted no longer maps a
position only moved over that range to REMOVED (fin-core `Mapping::map_from`); drop the #599
accepted-degradation exemptions in fin-wasm tests and specs.

## Status
- fin-core `Mapping::counterparts` + `StepMap::map_excusing` done; unit tests in `shift_map.rs`,
  engine test in `rebase_moves.rs`.
- fin-wasm pinned test flipped (`own_record_removing_a_moved_range_keeps_what_lies_there`),
  `removes_moved` / `sent_base` and the property exemption removed.
- sp4 §4.3 Recover rule amended; media-engine spec degradation text replaced.

## Next step
- Verification: fin-core full, props at 4096 cases, fin-wasm (seed 1, 8192), fin-store rebase,
  clippy, fmt, `pnpm gates`.

## Blockers/questions
- none

## Last verification
- `cargo test -p fin-core --test shift_map --test rebase_moves --test content_map`: pass.
