# p3-plugin-confine

## Goal
8B Task 16 (#193): plugins confined by 7C's plugin profile where it is in READY; the Linux row
after an ABI 3 and a Landlock-disabled run; PLUGINS_UNCONFINED gone where enforced.

## Status
- Plan section "Task 16 execution" in the 8B plan (decisions G–K from the 7C Task 16 review).

## Next step
- fin-sandbox: FIN_PLUGIN_PACKAGE mapping and stripping (test-first).

## Blockers/questions
- Owner (G): a @dev folder in Documents/Desktop/Downloads can't run where enforced; built as
  refuse-with-fix meanwhile.
- Owner (C, F): macOS 26 run; ABI 3 kernel and Landlock-disabled boot (needs a VM, host setup).
- Windows: `ssh finisher-win` refused on port 22 at 21:45 UTC; retry at the Windows steps.

## Last verification
- none yet
