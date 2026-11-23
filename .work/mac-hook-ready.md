# mac-hook-ready

Goal: #189 macOS hook row: `(Profile::Hook, Os::Macos)` in `fin_sandbox::status::READY`, plus
the e2e launcher assertion off Linux and a macOS `fin` hook under Seatbelt.

Status:
- Integration merged (READY now: plugin on three OSes + hook on macOS); spec 7 §25.3 records
  the run. The owner's 2026-11-22 decision (#189) lets macOS 27 results qualify the row.

Next step: Codex review; land.

Blockers/questions: none.

Last verification (the Mac, macOS 27.0.1, fd8766c32, 2026-11-23): fin-sandbox (test-hooks)
every binary ok; sandbox:suite macos/hook 22 denied, 0 uncontrolled, 1 allowed, 11 skipped,
0 failed; FIN_REQUIRE_SANDBOX=1 hooks-process + hooks-credential 51 passed, 13 skipped;
e2e hooks PASS; clippy clean.
