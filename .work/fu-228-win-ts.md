# fu-228-win-ts

Goal: fix the finisherd vitest failures of Windows CI run 46880310612 (Gitea #228 follow-up items 1-7).

Status:
- Done: 1 detect.ts by file URL; 2 proof socket path per platform; 3 driveless `/` on the CLI cwd's drive (product fix; `spell`'s `..` walk anchored there too, Codex review blocker); 4 codexo-7 boundary under a test budget; 7 reel names the warnings left (diagnostic only, cause unknown).
- Open: 5 agent-child-resume / agent-rpc restart tests: rmSync EPERM after stop(); handle not found (Linux cannot show it: unlinks open files).
- Open: 6 project-list close-then-rename EPERM; handle in the project folder after project.close not found.

Next step: on a Windows host (or the next Windows CI run), list open handles under the temp folder after stop()/project.close (handle.exe or Get-Process | Get-ChildItem modules) and close the owner; read reel's timeout message for item 7.

Blockers/questions: no Windows machine; this machine's worktree had no fin-node build (cargo not allowed here).

Last verification: walk fix: tsc --noEmit clean; check-test-waits clean; vitest agent-cli-home + agent-cli-paths*: 15 files / 1301 tests passed, 5 files (home, codexo-13..16) unloaded (no fin-node then); rerun with fin-node built never left the heavy queue.
