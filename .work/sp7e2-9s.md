# sp7e2-9s — 7E Task 9S (Codex's own shell, the guardian, modes)

Goal: plan 2026-11-18 auto-modes §3.3 (Task 9S) with §3.2, §3.5, §3.6–3.8, AM-1…AM-18, Q-W.

Status: built; review (B1, S1–S4, nits) fixed in 818fec68 + 25eef85e; #259 decided and
commented; follow-ups filed (#290–#294). Waiting for the owner's review and landing.

Next step: full Linux set at this head; record it below; land on integration (merge commit
deletes this file; close #292 then).

Blockers/questions: none open on this branch (the rest is in #290, #291, #293, #294).

Last verification: full set at 6f49b5f4 (code = this head): fmt, clippy, tsc, pnpm test
(5446 pass), test:gates (556), gates, e2e (FIN_REQUIRE_LANDLOCK=1), sandbox:suite PASS;
cargo test 5375 pass, 1 FAIL = fin cli_diagnostics_online flake #297 (fails 1/5 on integration too).
