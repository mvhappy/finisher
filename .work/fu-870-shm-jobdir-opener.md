# fu-870-shm-jobdir-opener

## Goal
#870: a media worker in the Windows `worker` AppContainer opens its own job's files.
fin-shm's Windows walk starts at the job directory (anchor) inside a container; the broker
grants the cold worker's capability TRAVERSE on the job dir, not inherited.

## Status
- fin-shm: `open/windows/anchor.rs`; `JobDir::resolve` anchors on access denied in an AppContainer.
- fin-sandbox: `AclGrant.inherit` (absent = true), `TRAVERSE`, cold-worker job-dir row.
- finisherd `grantTable` passes `g.inherit ?? true`.
- Specs: sp6 §3.4 as-built line, sp7 "The job host".

## Next step
- Windows run on the PC, merged with l4-189-windows-ready (commands in the PR/report):
  `cargo test -p fin-shm --test anchor_windows --test refusals` and
  `cargo test --release -p fin-workers --features test-hooks --test media_sandbox_windows -- --ignored`.
- l4's `container_support::Granted` must pass `a.inherit` to `acl::grant` (it hard-codes true).

## Blockers/questions
- None.

## Last verification
- 2026-11-29 (Linux): cargo test -p fin-shm -p fin-sandbox 274 passed; clippy -D warnings
  (linux and x86_64-pc-windows-msvc, CARGO_FEATURE_PURE=1 for blake3's C build); fmt clean;
  finisherd tsc + acl-broker grantTable vitest pass; gates 60/60. Windows run: not yet.
