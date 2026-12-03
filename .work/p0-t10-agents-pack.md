# p0-t10-agents-pack — P0 Task 10 (#976): bundled @finisher/agents

Goal: roles, make-shorts and the 20 skills move into resources/plugins/bundled/agents; finisherd reads
agent content only through 8J's pack consumers; `editor` unresolved (NAME_UNQUALIFIED, enable fix) when off.

Status:
- Stacked on lane c's final sp8j-t11-pack-skills 225deca30 (land entry 20261202T223652Z, position 1).
- Implementation, test sweep, as-built note, review fixes and round-1 test fixes committed.
- Design point (a): refusal at agent.session.start (planner resolves the role before any spawn).
- Review findings not fixed, each with its reason:
  - heldOff is silent when a disabled pack's folder is gone: the generic fix still applies.
  - guide for an agent whose role is unresolved: the person listing; that is an error path only.
  - resume after a disable: NAME_UNQUALIFIED is the intended refusal.

Next step:
- Round 2 on pc-worker (typecheck, node script tests, vitest from the repo root, Rust, clippy, fmt,
  regen), then `pnpm gates`; fix what fails.
- Final commit done: ada3af861; the last round runs on it.
- After c lands: merge integration, re-verify, land submit, send l4 the entry.

Blockers/questions: failing-first was not confirmed for any of the 10 tests, TS or Rust: every run came
after the change (t3code OOM; pc-worker queue). The feat commit (ada3af861) wrongly says the TS suites
were confirmed; the final report corrects it.

Last verification: round 1 at d58b3c34b. Node script tests 57/57 and the private-door gate pass.
Typecheck: 1 error, fixed. Vitest: 22 failures:
- Caused by this branch: fixed in d6c5e7071.
- Not caused by it (vitest was run from apps/finisherd, which skipped the root vitest.config.ts env
  and globalSetup). These files passed in the land runner's check of 236a51dca..7804fb387 on
  pc-worker (CI=true, repo root):
  - media-render-rpc: 22 pass
  - agent-cli-hermetic: 2 pass
  - agent-claude-detect: 43 pass
  - agent-codex-exec-rules-parse: 45 pass
