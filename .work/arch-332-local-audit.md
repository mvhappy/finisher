# arch-332-local-audit

- Goal: #332, audit the local preset's first use per session as a `grant` naming `local` (agent spec §10).
- Status: tests + fix; Codex review: aborted-signal first use fixed; `forget` caller is follow-up #399.
- Next step: in the stream checkout, run the tests at the test-only commit (expect failure) and at the tip; full set; Codex review; land.
- Blockers/questions: none.
- Last verification: secrets 20/20 (2 Windows-only skipped); both #332 tests fail on the pre-fix gateway.
