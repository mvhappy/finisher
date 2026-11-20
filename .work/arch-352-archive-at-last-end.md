# arch-352-archive-at-last-end
Goal: #352 archive a fully merged root when its last writer session ends (arch D42).
Status: plan decided (design review 2026-11-20); implementation next.
Next step: tests first (agent-cowriter-review), reviews/archive.ts, review-link sessionEnded restructure, spec notes.
Blockers/questions: none. On landing: file gap C (openSession failure path / crash skip the end check).
Last verification: none yet.
