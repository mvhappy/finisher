# sp7d-t20 — 7D Task 20: Claude Code auto mode and its own Bash

Goal: plan 2026-11-18-sub-project-7e-auto-modes §2 (AM-1…AM-18, Q-A/B/C/W), #259, #175.
Status: built and tested; 17/17 mutants killed; agent suites green; full Linux set running.
Next step: finish the full verification set; then the final commit (handoff out, issues filed).
Blockers/questions: none.
Open items (to Gitea issues at the end):
- wiring.ts does not pass `ClaudeDeps.toolRules`: no rulesAdvisory in production yet.
- Bash-sandbox proof route (TODO 7D Task 18): every instance reports "unavailable".
- #175 item 1 (unbound windows of a replaced instance) left for 7E Task 12N/19.
Last verification: gates 41/41; agent-*.test.ts 2818 (0 fail) via root config; fakes green.
