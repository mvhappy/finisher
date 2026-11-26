# arch-326-t6-lease-authority

## Goal
Arch D55 Task 6 (plan `docs/superpowers/plans/2026-11-23-arch-store-seam.md`): the
`LeaseAuthority` seam; `StoreLease`/`Fence` enums replaced; no behaviour change.

## Status
- Traits + `FolderLeaseAuthority` + `FixedLease` in `crates/fin-store/src/lease/authority.rs`.
- Store takes its contender from `Backends::authority` (default: the folder authority).

## Next step
- Review fixes (2026-11-26) applied: `HeldLease::release` doc, `Holder` non_exhaustive + `Holder::new`, plan notes for Task 7.
- Task 7 (separate): creator's wait polls `observe`; non-local folder with an authority;
  gate's `folder_and_lease_classes_are_empty_after_d55`; specs.

## Blockers/questions
- none

## Last verification
- 2026-11-26: cargo test -p fin-store (1268 passed, 0 failed); clippy fin-store +
  fin-store-xhost -D warnings clean; pnpm gates 57/57. Task 6 done; review pending.
