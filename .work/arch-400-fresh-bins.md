# arch-400-fresh-bins
Goal: #400, tests never run a stale cargo-built binary (fin, fin-eval, fake-claude, fake-codex) from $CARGO_TARGET_DIR.
Status: implemented (`apps/finisherd/test/support/fresh-bins.ts` global setup); reproduced and fixed with agent-claude-auto.
Next step: full set, Codex review, land; then #389 (check whether it is this).
Blockers/questions: none.
Last verification: fresh-bins, cargo-target, agent-claude-isolation tests 24/24; agent-claude-auto 23/23 over a stale fake (0/23 before); finisherd typecheck ok.
