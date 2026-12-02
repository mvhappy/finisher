# p8j-t7-role-schemas (#881, 8J Task 7)

Goal: role and saved-prompt schemas in `fin-plugin-api` (`definitions/`), JSON Schema export,
generated TS; finisherd decodes through fin-node `parseRole`/`parseSavedPrompt`.

Status: implemented, generated, reviewed (Opus: no blockers; fixes in the review commit).
Lane C stacks #884/#885 on this branch: push fixes promptly, never rewrite history.

Next step:
- pnpm gates green on this branch; rerun fin-plugin-api definitions tests after the review commit.
- After #877 lands: merge origin/sp4c-edit-breadth (pnpm regen --merge on conflicts), gates +
  touched tests, `land submit --lane l2 --task 881 --skip-check`, `land wait --timeout 115m`.

Blockers/questions: stacked on #877 (p5-8j-t4-egress); land only after it lands.

Last verification: vitest agent-saved-prompts, agent-rules-cost-over, agent-roles(-rust),
agent-rules-args, agent-credentials, agent-review-link, agent-tool-call, agent-critic-identity,
core-types generated, fin-node exports-pin/canonical, contracts scopes: pass; cargo test
fin-plugin-api definitions_*: pass; clippy -D warnings fin-plugin-api, fin-node, fin-store: pass.
