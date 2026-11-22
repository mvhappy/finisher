# p3-ready-rows

## Goal
#189: `plugin` in READY on Linux and macOS (owner, 2026-11-22: kernel 7.0 and macOS 27 qualify),
the decisions recorded; then Windows after #444; close #189 when all three rows are in.

## Status
- READY rows added (two feat(sandbox) commits); decisions recorded in spec 7 §25.3/§25.5,
  7C plan, spec 8 §16.1/§23.5/§24.4, 8A plan Task 15.

## Next step
- Linux full set (with the AppArmor userns restriction back: #433 cases should pass); Mac:
  plugin tests + e2e plugin-code; Codex review; land; close #433 on merge if green.
- Then #444 on Windows (SSH over Tailscale, scheduled task), the Windows row, close #189.

## Blockers/questions
- none

## Last verification
- Linux: fin-sandbox status test ok.
