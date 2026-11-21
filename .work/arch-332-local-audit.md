# arch-332-local-audit

- Goal: #332, audit the local preset's first use per session as a `grant` naming `local` (agent spec §10).
- Status: PAUSED (owner order 2026-11-21). Tests + fix + Codex review fix (aborted-signal request is no use) done; `forget` caller is follow-up #399.
- Next step: finish the full set (pnpm test, gates, e2e, `cargo test -p fin` once the machine is less loaded), then land.
- Blockers/questions: none. Machine overload: `cargo test -p fin` failed with "finisherd did not start" at load 60-78.
- Last verification: secrets 20/20; both #332 tests fail on the pre-fix gateway; cargo test --workspace (fin-workers flakes #348; fin cli_note needs a fresh fin-node), clippy ok.
