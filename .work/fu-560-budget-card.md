# fu-560-budget-card

Goal: #560, no reader sees a budget stop without its card, nor an ended session's credential still answering.

Status: fix committed: `RuntimeEngine.stop` writes `interrupted {BUDGET_EXCEEDED}` and the budget card in one transaction before the stop's effects; `after()` does credential effects before stopping the provider.

Next step: review and land into sp4c-edit-breadth; close #560 citing the merge.

Blockers/questions: none.

Last verification: vitest agent-console, agent-carve, agent-subagents, packages/eval record.test: 8 failing before, 74/74 after; vitest apps/finisherd/test/agent- + packages/eval: only unrelated failures (#470, a late-probe card in agent-harness-runtime, agent-sandbox-seams source check); finisherd tsc clean.
