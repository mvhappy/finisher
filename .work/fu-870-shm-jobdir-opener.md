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
- l4-189 lands first (queued): then merge integration here, make `container_support::Granted`
  pass `a.inherit` to `acl::grant`, and drop `#[ignore]` on media_sandbox_windows once p3b's run passes.
- Plugins: the SDK's `checked_open` (fin-plugin-sdk files.rs) gets no anchor; check on Windows
  (a Rust SDK plugin reading an input under default server data) before filing anything.

## Blockers/questions
- None.

## Last verification
- 2026-11-29 (Linux): cargo test -p fin-shm -p fin-sandbox 274 passed; clippy -D warnings
  (linux and x86_64-pc-windows-msvc, CARGO_FEATURE_PURE=1 for blake3's C build); fmt clean;
  finisherd tsc + acl-broker grantTable vitest pass; gates 60/60. Windows run: booked with p3b (c13604).
- Security review (Opus, read-only): CLEAN; option 3 (key comment) applied.
