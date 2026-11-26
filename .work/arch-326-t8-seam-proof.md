# arch-326-t8-seam-proof

Goal: arch D55 plan Task 8 — a test-only in-memory folder and lease authority, and the
tests proving a `Store` runs on them (plan `2026-11-23-arch-store-seam.md`, #326).

Status: built. `tests/seam_support/mem_lease.rs` (`MemLeaseAuthority`), store tests in
`tests/folder_seam.rs`, trait tests in `tests/lease_seam.rs`; specs and plan say built.
No trait gap found; no production file changed.

Next step: review (plan 8.3), merge into `sp4c-edit-breadth`; then close #326 citing the
merge commit and comment on #215/#216 (owner/lead, not this branch).

Blockers/questions: none. Plan 7.4 (NAS run) still owed from Task 7.

Last verification (2026-11-26): `cargo test -p fin-store --features test-hooks` 1285 passed;
`cargo build -p fin-store-xhost`; `cargo clippy -p fin-store -p fin-store-xhost --all-targets
-- -D warnings`; `node scripts/check-test-hooks.mjs`; `pnpm gates`.
