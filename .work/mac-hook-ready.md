# mac-hook-ready

Goal: #189 macOS hook row: `(Profile::Hook, Os::Macos)` in `fin_sandbox::status::READY`, rerun
on the current integration tree, plus the e2e launcher assertion off Linux and a macOS `fin` hook
under Seatbelt. Proposed, not merged: the owner reviews.

Status:
- Row cherry-picked from macval-sbx-ready (conflict in the READY comment resolved).
- scripts/e2e/hooks.mjs asserts the launcher on macOS (probe write EPERM).
- hooks-credential.test.ts: the fin-hook launcher case runs on macOS (FIN_SERVER is fin.sock).

Next step: owner review; spec 7 §25.3 (a hot zone for this run) still names the row as owed.

Blockers/questions:
- Owner: macOS 26 (the D31 minimum) still needs a passing run with the row on.

Last verification (the Mac, macOS 27, 2026-11-19): sandbox:suite macos/hook 22 denied,
0 uncontrolled, 1 allowed, 11 skipped, 0 failed; hooks-process + hooks-credential with
FIN_REQUIRE_SANDBOX=1 59 passed; e2e 20/20; cargo test --workspace and pnpm test fail only in
cases that fail on integration without the row too (#262-#265, #261, #233, #232).
- After merging integration 27ed9895: fin-sandbox (test-hooks) all ok; fin-workers
  self_sandbox_macos 7/7 (host_sandbox, media_sandbox are Linux-only).
