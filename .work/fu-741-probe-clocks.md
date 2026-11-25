# fu-741-probe-clocks

Goal: #741 — agent test files that ask path probes in-process hold the probe clock still, so a probe missing its 100 ms wait under load never turns a card into the fail-closed one.
Status: implemented. `holdProbeClock()` (test/support/probe-clock.ts: `useProbeClock(manualProbeClock().clock)` per test, restored in afterEach; `wall()` for a timeout test) in agent-permissions, -path-rules, -claude-permissions, -builtin-rules, -cli-home, and, found by an instant-expiring clock sweep of 52 agent test files, -claude-auto, -lift-cost, -portable-names, -workspace-capture. Timeout tests (hung or dead mounts) keep the wall clock.
Next step: review, then merge into sp4c-edit-breadth (coordinator).
Blockers/questions: none. Unrelated, failing on the base too: hooks-session.test.ts runtime_files_within_size (runtime.ts 597 > 595 lines).
Last verification: see the commit; pnpm gates pending at handoff write.
