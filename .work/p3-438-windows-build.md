# p3-438-windows-build

## Goal
fin-sandbox tests/profiles.rs compiles on Windows again (CODEX_DIR was gated off; #438 review fix).

## Status
- CODEX_DIR no longer cfg(not(windows)).

## Next step
- Windows run of profiles; review; land.

## Blockers/questions
- None.

## Last verification
- clippy --test profiles clean for x86_64-pc-windows-gnu and Linux.
