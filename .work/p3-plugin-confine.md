# p3-plugin-confine

## Goal
8B Task 16 (#193): plugins confined by 7C's plugin profile where it is in READY; the Linux row
after an ABI 3 and a Landlock-disabled run; PLUGINS_UNCONFINED gone where enforced.

## Status
- Built: FIN_PLUGIN_PACKAGE (dev folders confined, stripped from the env), warm under the
  profile, dev-folder refusal at load, SANDBOX_UNAVAILABLE + plugin.exit sandbox,
  plugins-confinement.test.ts, tests follow caps, e2e plugin-code enforced steps, spec 8 §16.1.
- Plugin tests pass on Linux with FIN_TEST_SANDBOX_READY=plugin on and off.

## Next step
- Land without a row. The Linux row: after the ABI 3 + Landlock-disabled runs (owner: VM)
  and #443; macOS row: owner (macOS 26); Windows row: #444, #443.

## Blockers/questions
- Owner (G): a @dev folder in Documents/Desktop/Downloads can't run where enforced; built as
  refuse-with-fix meanwhile.
- Owner (C, F): macOS 26 run; ABI 3 kernel and Landlock-disabled boot (needs a VM, host setup).
- Windows: runs over SSH (Tailscale) through a non-elevated scheduled task; plugin tests owed.

## Last verification
- Linux, after merging integration b0643f447 (#300): clippy ok; cargo test --workspace ok
  but reaper_linux's signal case (load; passes alone, flake filed); pnpm test only #433;
  gates 50/50; e2e plugins + plugin-code (row off and on) pass.
- Linux (merged integration b15301527): clippy -D warnings ok; cargo test --workspace ok;
  gates 50/50; pnpm test: only the #433 cases fail (6); pnpm e2e: every scenario but
  sandbox (#433) passes; plugin tests and e2e plugin-code pass with the row on and off.
- macOS 27 (9ce9816e): fin-sandbox tests, plugin tests on/off, e2e plugin-code on/off pass.
- Windows 11 (1ea0662c3): row off 1 failure (warm memory_limit, under check), row on 73
  (#444: a confined Node plugin cannot read its package); no Windows row is added.
- Four Codex reviews answered; pre-activation items #443, #444.
