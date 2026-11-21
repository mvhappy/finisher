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
- e2e plugin-code on/off (running); Mac run; Codex review; full set; land without the row.
- The Linux row: after the ABI 3 + Landlock-disabled runs (owner: VM); macOS row: owner (26).

## Blockers/questions
- Owner (G): a @dev folder in Documents/Desktop/Downloads can't run where enforced; built as
  refuse-with-fix meanwhile.
- Owner (C, F): macOS 26 run; ABI 3 kernel and Landlock-disabled boot (needs a VM, host setup).
- Windows: `ssh finisher-win` refused on port 22 (21:45 UTC and again later); Windows rows owed.

## Last verification
- Linux: fin-sandbox tests + clippy ok; plugin tests (22 files + warm + confinement +
  diagnostics) pass with the plugin row on and off.
