# sp7d-t20 — 7D Task 20: Claude Code auto mode and its own Bash

Goal: plan 2026-11-18-sub-project-7e-auto-modes §2 (AM-1…AM-18, Q-A/B/C/W), #259, #175.
Status: fake done (e3148a11); adapter, launch, probe, auto/protocol-auto/git-bash/bash-sandbox in;
  Claude suite 47 failing (old policy-allow and brokered-shell expectations) being reworked.
Next step: fix failing Claude tests; budget pin test; e2e both modes; #259/#175 comments; plan 7D docs.
Blockers/questions: none.
Decisions so far:
- Bash sandbox keys from the 2.1.322 bundle (2.1.321 not on host): sandbox.enabled,
  autoAllowBashIfSandboxed:false, allowUnsandboxedCommands:false, network.allowAllUnixSockets
  (Linux) / allowUnixSockets (macOS). TODO(7D Task 18) on 2.1.321.
- Probe proof needs a Bash call; 2.1.321 runs one only on a model turn (no `!cmd` in -p,
  checked on 2.1.322 unsigned), so real-CLI instances report "unavailable" until Task 18.
- `claude sandbox status` (2.1.322) on this host: unavailable, "socat not installed".
Last verification: none yet.
