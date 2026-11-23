# arch-326-folder-gate

## Goal
Arch D55 (#326) Tasks 1-2 of plan `docs/superpowers/plans/2026-11-23-arch-store-seam.md`: the folder-I/O ratchet, `SegmentStore` + `LocalFolder` (unused), the design notes in the specs.

## Status
- Task 1 done: `crates/fin-store/tests/folder_io_gate.rs` (per file, fn, call, count; classes per tables A-C; Task 7 case ignored).
- Task 2 done: `crates/fin-store/src/folder/{mod,key,local,conformance}.rs`, `src/store_debug.rs`; nothing in the store uses the seam.
- Step 1.3 spec notes done (sub-project 4 §3, §4.9.6, §6; arch §5, §6.7).

## Next step
- Step 2.4: Codex review of Tasks 1-2 (the trait against tables A-C, the gate's patterns), then merge into `sp4c-edit-breadth`.

## Blockers/questions
- `list` of a missing directory is empty (review fix: scan's rule), not NotFound as Step 2.1 named it; callers that error on a missing directory (recover/import_dir) must stat first in Task 4.
- LocalFolder does not consult scan's test-only hide hook (`is_hidden`); Task 4 moves it with the scan.
- Link checks run on the reserved dirs only (segments, snapshots, compaction); some call sites check fewer times (export/prepare, compact/pack read, devices): Tasks 3-4 compare per call site.
- `check-clippy-config` gate fails on integration already (#549).

## Last verification
- `cargo test -p fin-store folder`, `--test folder_io_gate`, `cargo clippy -p fin-store --all-targets -- -D warnings`, `cargo build -p fin-store-xhost`: pass (macOS).
