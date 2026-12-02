# fu-228-win-ts

Goal: fix the finisherd vitest failures of Windows CI run 46880310612 (Gitea #228 follow-up items 1-7).

Status:
- Done: 1 detect.ts by file URL; 2 proof socket path per platform; 3 driveless `/` on the CLI cwd's drive (product fix); 4 codexo-7 boundary under a test budget; 7 reel names the warnings left (diagnostic only, cause unknown).
- Open: 5 agent-child-resume / agent-rpc restart tests: rmSync EPERM after stop(); handle not found (Linux cannot show it: unlinks open files).
- Open: 6 project-list close-then-rename EPERM; handle in the project folder after project.close not found.

Next step: on a Windows host (or the next Windows CI run), list open handles under the temp folder after stop()/project.close (handle.exe or Get-Process | Get-ChildItem modules) and close the owner; read reel's timeout message for item 7.

Blockers/questions: no Windows machine; this machine's worktree had no fin-node build (cargo not allowed here).

Last verification: tsc --noEmit (finisherd) clean; vitest on the 5 touched test files: 289 passed, 1 failed (signin_prints_and_runs_nothing: lane c's, fails here because the shell exports CLAUDE_CONFIG_DIR); check-test-waits clean.
