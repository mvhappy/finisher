# p3-593-win-rows

## Goal
#593: the Windows rows of the client-path harness run (macOS rows landed in e3d44b7a1).

## Status
- Windows 11 (build 26300): chromium and electron pass, open-codecs skips (by design).
- Fix: the run's folders are removed with retries (teardown hit EPERM on both rows).
- README: Windows rows, TEMP access (SERVER_DATA_UNSAFE on a TEMP granting others).

## Next step
- Review, then land; close #593.

## Blockers/questions
- None.

## Last verification
- Linux: harness-run-env.test.ts 7 passed (new case failed before the fix); tsc clean.
- Windows (private TEMP): harness client-path 2 passed, 1 skipped, no folders left;
  harness-run-env.test.ts 7 passed. User TEMP on that PC: refused SERVER_DATA_UNSAFE
  (foreign inheritable ACEs from other software; not changed).
