# p5-8j-t3-scrub-spill

Goal: 8J Task 3 (#875): command `data` path-scrubbed for agent/mcp callers (M2) on the RPC answer
and every job view; spilled above 16 KiB to `workspace/<session>/plugin-data/` (M3); 1 MiB unchanged.
Plan: `docs/superpowers/plans/2026-11-28-sub-project-8j-agent-content.md` on `home/p5-plan-8j`, Task 3, Decision 5.
Stacked on `home/p5-8j-t2-agent-tick`.

Status: tests being written.
Next step: failing tests (test/plugins-command-data.test.ts), then command-data.ts, spill.ts, viewsFor.
Blockers/questions: none.
Last verification: none yet.
