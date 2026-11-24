# arch-d55-seam-b

Goal: D55 (#326) store-seam plan Tasks 3–5 (`docs/superpowers/plans/2026-11-23-arch-store-seam.md`): folder writes, then reads, through `SegmentStore`; `Store` holds the folder. No behaviour change.

Base: `home/sp4c-edit-breadth` b9d74eeb2. Do not merge; report back to lane E.

## Status
- Task 3 (write side): done (commit below).
- Task 4 (read side): not started.
- Task 5 (Store holds folder, specs, MemFolder proof): not started.

## Next step
- Task 4: scan (`Scanner::scan_folder`), import/*, rebuild/seeds, recover/*, status, reserved, orphans, tick, verify through the folder.

## Blockers/questions
- none

## Last verification
- Task 3: `cargo test -p fin-store --features test-hooks` all 81 binaries green before the gate lowering; gate + folder_seam green after; clippy (test-hooks, all targets) clean.
