# fu-748-plugin-renamed

Goal: #748 — agent.rules.localize marks a plugin command's old spelling `renamed`, as agent.rules.list does (server naming with plugin name sets).
Status: implemented, not yet verified. localize.ts takes `naming` (LocalizeDeps), rules-rpc.ts passes deps.naming; test added in agent-rules-localize.test.ts (first describe); spec sentence in sp7 §11 (#550 bullet).
Next step: run `pnpm exec vitest run apps/finisherd/test/agent-rules-localize.test.ts apps/finisherd/test/agent-plugin-aliases.test.ts` (with CARGO_TARGET_DIR set), `pnpm -C apps/finisherd exec tsc --noEmit -p tsconfig.json`, show the new test fails with localize.ts reverted, then `pnpm gates`. Paused by the owner's reorder.
Blockers/questions: none. Lane B (fu-571-output-pass) changes other lines of agent-rules-localize.test.ts and rules-rpc.ts; this branch keeps off them.
Last verification: none yet.
