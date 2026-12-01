# fu-eval-oracle-flake (#1051)
Goal: eval check.test.ts oracle/null test no longer fails under load (finisherd start wait).
Status: fix + deterministic test committed (server.ts start wait is event-based; server-ready.test.ts).
Next step: loaded reproduction before/after (10 passing loaded runs), eval vitest + typecheck, full gates.
Blockers/questions: none.
Last verification: server-ready.test.ts red before fix, green after.
