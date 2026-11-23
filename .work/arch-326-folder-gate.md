# arch-326-folder-gate

## Goal
Arch D55 (#326) Tasks 1-2 of plan `docs/superpowers/plans/2026-11-23-arch-store-seam.md`: the folder-I/O ratchet, `SegmentStore` + `LocalFolder` (unused), the design notes in the specs.

## Status
- Task 1 done: `crates/fin-store/tests/folder_io_gate.rs` (per file, fn, call, count; classes per tables A-C; Task 7 case ignored).
- Task 2 done: `crates/fin-store/src/folder/{mod,key,local,conformance}.rs`, `src/store_debug.rs`; nothing in the store uses the seam.
- Step 1.3 spec notes done (sub-project 4 §3, §4.9.6, §6; arch §5, §6.7).

## Next step
- Re-review of the second Fable fixes (named entries, lazy identity, gate additions), then merge into `sp4c-edit-breadth`.

## Blockers/questions
- `check-clippy-config` gate fails on integration already (#549).

## For Tasks 3-4 (recorded, not built)
- S1: `project_file.rs:219`, `:237-241` touch the folder's parent, which a `FolderKey` cannot name.
- S1: `is_dir()`/`exists()` on the root and `.finisher` follow links; `stat` does not.
- S1: `recover/import_dir.rs:43-48` reads with a size cap; `read` has none.
- S4: callers that fail on a missing dir today (`recover/import_dir.rs:25`; `compact/manifest.rs:136` on NotADirectory) need a `stat` first: `list` lists those empty.
- `list` names every entry with its own `meta` result: the scan skips `Err(NotFound)` and fails on another `Err`; name-only callers use the name; `Listing::cut_short` when the iterator fails.
- LocalFolder consults `scan::hooked_placeholder` only; `hooked_pending_deletion`, `hooked_locked` and the hide hook (`is_hidden`) move with the scan.
- Link checks: reserved dirs and `.finisher` for listing; some call sites check fewer times (export/prepare, compact/state, the compact/pack read): compare per call site.
- `identity(key)` is asked for where the scan calls `file_identity` today (cached regular non-placeholder files): one `lstat` more per cached file on Unix, where the listing gave it free; measure on a NAS.
- Gate blind spots: `use super::*` inheriting imports, `type F = std::fs::File`, non-std I/O (tempfile persist, libc).
- Under test hooks `Meta.placeholder` can be true where `compact/state.rs:181` (`fsio::is_placeholder` only) says false: check the `mark_placeholder` tests when that caller moves (Task 3).

## Last verification
- After the second Fable fixes: `cargo test -p fin-store folder`, `--test folder_io_gate`, `cargo clippy -p fin-store --all-targets -- -D warnings`, `cargo build -p fin-store-xhost`, `check-file-size`: pass (macOS).
