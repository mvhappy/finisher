# fu-228-win-root

## Goal
#228: the CLI-home guard denies every Windows root-relative, drive-relative, UNC/device and NT
object-namespace form that reaches a CLI home (the GitHub windows-2025 run: finisherd on `D:`,
home on `C:`), every tool, every mode; the oracles model Windows (and each CLI's resolver) independently.

## Status
- Reported CI failures were already fixed on integration (3d8318b76, 0daa14d54).
- Codex review of 9b60f8daf: fixed in b3f4bbcef.
- Opus review of b3f4bbcef: B1 (absolute Glob root cut as Claude Code's Glob cuts it, separator
  dropped: `/d/*` searches `\d`, not `D:\`) and B2 (`\??\…`, `\Device\`, `\GLOBALROOT\`,
  `\DosDevices\` refused) fixed; 8.3 rule narrowed to the short-name shape.
- Opus review round 3 of 68266342a: LAND (optional items dropped: rawOf platform in #capped/touchedBy only matters under a simulated platform; `/c/x` Codex patch refusal is documented fail-closed; cwd-drive assumption predates the branch).
- Merged home/sp4c-edit-breadth (6f77dc46e); submitted to land without --task (#228 stays open for a Windows CI run).

## Next step
- land wait; then confirm on a Windows CI run (the host oracle's Windows-only cases run only there).

## Blockers/questions
- none

## Last verification
- 68266342a (Linux): agent-cli-paths-win-root/-platforms red with B1, B2, 8.3 each reverted alone.
- vitest agent-cli-home, agent-cli-paths*, agent-path-rules*, agent-trust: 26 files, 1517 passed, 4 skipped.
- check-typecheck, check-file-size, check-commit-messages, gates --fast (36 passed): pass.
