# fu-228-win-root

## Goal
#228: the CLI-home guard denies every Windows root-relative, drive-relative and UNC/device form
that reaches a CLI home (the GitHub windows-2025 run: finisherd on `D:`, home on `C:`), every tool,
every mode; the oracles model Windows (and each CLI's resolver) independently.

## Status
- Reported CI failures were already fixed on integration (3d8318b76, 0daa14d54).
- Codex review of 9b60f8daf (Glob root re-spelled onto the wrong drive; `D:/*.txt` over-refused;
  oracle split before resolving, wrong patch resolver, no `move_path`): fixed in the next commit.
- Not submitted to the land queue (coordinator's call).

## Next step
- Coordinator: re-review, then land; confirm on a Windows CI run (the host oracle's Windows-only reviewed cases run only there).

## Blockers/questions
- none

## Last verification
- see the commit after 9b60f8daf (red per reverted fix, then the requested suites, typecheck, file-size, test-waits, commit-messages).
