# sp7d-t20 — 7D Task 20: Claude Code auto mode and its own Bash

Goal: plan 2026-11-18-sub-project-7e-auto-modes §2 (AM-1…AM-18, Q-A/B/C/W), #259, #175.
Status: worktree set up from home/sp4c-edit-breadth fcd5d7b1; baseline built.
Next step: fake-claude §2.2 (runner/auto.rs, fake_claude_auto.rs), then TS adapter.
Blockers/questions: none.
Decisions so far:
- Bash sandbox keys from the 2.1.322 bundle (2.1.321 not on host): sandbox.enabled,
  autoAllowBashIfSandboxed:false, allowUnsandboxedCommands:false, network.allowAllUnixSockets
  (Linux) / allowUnixSockets (macOS). TODO(7D Task 18) on 2.1.321.
- Probe proof needs a Bash call; 2.1.321 runs one only on a model turn (no `!cmd` in -p,
  checked on 2.1.322 unsigned), so real-CLI instances report "unavailable" until Task 18.
- `claude sandbox status` (2.1.322) on this host: unavailable, "socat not installed".
Last verification: none yet.
