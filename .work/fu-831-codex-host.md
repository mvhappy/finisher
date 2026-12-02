# fu-831-codex-host

Goal: Codex sessions get their tools: the code-mode host from the user's own Codex install, never shipped (#831, owner 2026-11-30).
Base: home/fu-874-followups (lane c's #874; lands first), merged at 8834d4c5a; home/sp4c-edit-breadth merged at 5914fcafa.

## Status
- Launch forces code_mode_host/code_mode_interrupt on for command roles; detection refuses a missing, untrusted or mismatched host (codex/host.ts); spec 7 §4.6 entry.
- The binary's and the host's denied-grant refusals share install.ts deniedGrantHolding; the confined probe test's denied host is in ~/.ssh.
- The probe's CODEX_HOME is #831's sandbox-set throwaway home on every OS; #861's Windows-only probeSpawnEnv went at the sp4c merge (its spelling check stays as probeHomeSpellings).

## Next step
- Codex review (lane b), then land after #874.

## Blockers/questions
- Fix agent-claude-detect `unidentified_account_refused_on_every_os`: its simulated win32 leg reads the vitest config's POSIX CLAUDE_CONFIG_DIR, which ddb48fa61's fully-qualified home check now refuses (`relativeHome`); the leg needs a Windows-named home its fake can still read.
- A standalone Codex's host in ~/.codex is still refused (`codeModeHostDenied`): #874's hole covers only the launched program, not the host grant.

## Last verification
- pc-worker, after the sp4c merge: tsc --noEmit (apps/finisherd) clean; vitest from the repo root on agent-codex-*, agent-sandbox*, agent-cli-trust, agent-trust, agent-claude-detect: 622 pass, 5 skip, 1 fail (the claude-detect test above); land-plan node tests 43/43.
- Not run here (pc-worker load rule): full `node scripts/gates.mjs`, any cargo build or check (fin-core names_details.rs and macOS apply.rs resolutions are unbuilt; apply.rs only builds on macOS).
