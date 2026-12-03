# fu-870-win-shortpath

## Goal
Windows CI `media_sandbox_windows::look_and_thumbs_…` green (#870): `SHM_REFUSED` on the job
dir when `TEMP` is the 8.3 `C:\Users\RUNNER~1\…`.

## Status
- Trigger confirmed: 8.3 spellings handed to the contained worker. p3b (Win 11, TEMP aliased
  FIN-8D~1): run A @088ddc6cb FAILS (ORIGINALS_MISSING, fin-library `link`: source final path
  != handed alias path), run B @206159770 PASSES 2/2. finisherd already hands long paths.
- Unconfirmed: CI's exact call (SHM_REFUSED io/5 on the job dir via RUNNER~1). The "listing
  needed" guess is contradicted by p3b's run A (anchor passed there); comments corrected.
  fin-shm now names a failed final-path query, so the next CI run shows it.
- Merged origin/sp4c-edit-breadth (7c7842916).

- Fix is test-side only; production already hands long paths (main.ts:133, vetted.ts:405,
  open-project.ts:138, registry.ts:353). fin-library's 8.3 refusal is by design
  (source_windows.rs:216) and unreachable via finisherd: no fin-library change.

## Next step
- Watch GitHub run 47142904866 `ci (windows-2025)` (head 96c532362); report to L3.
  the profile level (RUNNER~1) without admin on p3b's PC.

## Blockers/questions
- none

## Last verification
- pnpm gates on pc-worker @96c532362: 66/66 pass, exit 0 (claude-m delegate)
- GitHub CI run 47142904866 (draft PR #2): sandbox jobs green; ci (windows-2025) pending
- p3b Windows (#870 comment 21259): clippy fin-shm+fin-workers clean at A and B; A fails
  (skipped ORIGINALS_MISSING link), B 2/2 pass, no SKIPs
- clippy windows-gnu fin-shm clean; fin-shm Linux tests 85 passed; fin-workers can't
  cross-build here (no mingw)
