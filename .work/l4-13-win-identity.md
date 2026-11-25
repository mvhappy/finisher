# l4-13-win-identity

## Goal
#13: Windows `win_identity.rs` refuses a symlink/reparse point instead of following it; built and tested on Windows.

## Status
- Fix and cross-platform test `identity_refuses_a_link` committed; Linux green.

## Next step
- Windows row (P3b, Windows PC): `cargo clippy -p fin-node --tests -- -D warnings`, `cargo test -p fin-node --test models identity`.

## Blockers/questions
- Waiting on the Windows run; no MSVC cross toolchain on Linux workers.

## Last verification
- Linux: `cargo test -p fin-node --test models identity`: 3 passed.
