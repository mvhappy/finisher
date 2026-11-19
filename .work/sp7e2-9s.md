# sp7e2-9s — 7E Task 9S (Codex's own shell, the guardian, modes)

Goal: plan 2026-11-18 auto-modes §3.3 (Task 9S) with §3.2, §3.5, §3.6–3.8, AM-1…AM-18, Q-W.

Status: branch from integration fcd5d7b1; nothing committed yet beyond this file.

Next step: launch.ts modes/features/tools (failing tests first), then rpc PROBE_METHODS +
generator, probe proof per mode, notices, known-safe, fake-codex, #259, full set.

Blockers/questions:
- Codex 0.167.0 has no built-in known-safe list (exec_policy.rs: untrusted → Prompt for every
  unmatched command); known-safe.ts vendors an empty list, fails closed.

Last verification: none yet.
