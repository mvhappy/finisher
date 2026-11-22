# arch-332-local-audit

- Goal: #332, audit the local preset's first use per session as a `grant` naming `local` (agent spec §10).
- Status: review (2026-11-22) blocker fixed: the local first use is audited at the transport send (onSend), real-transport test; spec notes restart behaviour.
- Next step: Codex re-check, full set, land.
- Blockers/questions: none. Machine overload: `cargo test -p fin` failed with "finisherd did not start" at load 60-78.
- Last verification (2026-11-21): secrets 20/20 (both #332 tests fail pre-fix); cargo test --workspace (fin-workers flakes #348 only), clippy ok, cargo test -p fin ok, gates 47/47, e2e ok; pnpm test 72 failures under load avg 40-60, nearly all test timeouts.
