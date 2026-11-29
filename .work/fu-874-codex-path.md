# fu-874-codex-path

Goal: #874 owner decisions A (the user's codex, pin as drift reference) and B (CLI homes from the
login shell + agents.<cli>.home), plus the Codex-review fixes on 014e68664 and on e1c555581.

Status: review-of-e1c555581 fixes 1-9 coded and pushed (880c0a8ab + spec 7 amendment); nothing
verified yet: the build and tsc were stopped at their time limits on an overloaded machine.

Next step (when lane c gives the build slot):
- target dir $HOME/.cache/fin-targets/lane-c-874b; build fin-node and fin (nice -n 10, 6 jobs).
- finisherd tsc; targeted vitest: agent-cli-locate, agent-codex-probe-wiring, agent-codex-detect,
  agent-claude-detect, agent-claude-account, agent-cli-home, sandbox-login-path,
  agent-codex-session, agent-claude-session, agent-codex-models; fix what fails.
- merge origin/sp4c-edit-breadth (pnpm regen --merge on conflict), pnpm install --frozen-lockfile, push.
- LAND_BASE=$(git merge-base HEAD origin/sp4c-edit-breadth) bash scripts/land-check.sh; fix and repeat.
- delete the target dir.

Blockers/questions:
- Owner: packaging still fetches the pinned codex (scripts/codex-pin.mjs); unused at runtime. Remove?
- Owner: macOS admin group (Intel Homebrew /usr/local/bin): no exception; one line in trustedGroups.
- Risk: sign-in line builders now read the chosen home; exact-output tests may see a test CODEX_HOME.

Last verification: sandbox-login-path 5x + 8x parallel (load 60-135) + 2x FIN_STRICT_TIMING=1 green; rest of e1c555581 fixes unverified.
