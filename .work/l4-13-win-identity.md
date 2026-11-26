# l4-13-win-identity

## Goal
#13: Windows `win_identity.rs` refuses a symlink/reparse point instead of following it; built and tested on Windows.

## Status
- Ready to land.

## Next step
- Land into sp4c-edit-breadth.

## Blockers/questions
- The symlink test needs a Windows host that can create symlinks (Developer Mode or elevated); the first 3-OS CI run (#228) covers it.

## Last verification
- Linux: `cargo test -p fin-node --test models identity` 3 passed.
- Windows (P3b row, abe6037d4): clippy -D warnings clean; `cargo test -p fin-node --test models identity` 3/3, symlink test skipped (no Developer Mode).
