# fu-228-win-root

## Goal
#228: the CLI-home guard denies every Windows root-relative, drive-relative and UNC/device form
that reaches the home (the GitHub windows-2025 run: finisherd on `D:`, home on `C:`), every tool,
every mode; the host oracle models Windows the same way.

## Status
- Fix and tests committed; reported CI failures were already fixed on integration (3d8318b76, 0daa14d54).
- Not submitted to the land queue (coordinator's call).

## Next step
- Coordinator: review, then land; confirm on a Windows CI run (the host oracle's new Windows-only reviewed cases run only there).

## Blockers/questions
- none

## Last verification
- vitest agent-cli-home, agent-cli-paths*, agent-path-rules*, agent-trust (Linux): 25 other files pass; agent-cli-paths-win-root 4/4.
- check-typecheck, check-file-size, check-test-waits: pass.
