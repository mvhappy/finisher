# arch-332-local-audit

- Goal: #332, audit the local preset's first use per session as a `grant` naming `local` (agent spec §10).
- Status: tests (first commit) + implementation in `secrets/gateway.ts` (`localUse`, `grantAuditRow`), `agent/wiring.ts` sink; spec §10 note. Written in a scratch worktree while the checkout ran #336's set; not run yet.
- Next step: in the stream checkout, run the tests at the test-only commit (expect failure) and at the tip; full set; Codex review; land.
- Blockers/questions: none.
- Last verification: none yet.
