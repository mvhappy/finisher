# audit-m2: a folder-less path rule meets every workspace search (#284)

## Goal
- A path rule with no folder part (`password*`, `*.key`, `**/.env`, `*`) meets every search rooted at or inside the workspace; rules with a folder keep the at-or-inside-the-folder rule (owner, 2026-11-19).

## Status
- Fix, tests and spec §7.4 done; AM-0 (`home/sp4c-edit-breadth` at `fcd5d7b1`) merged in with no conflict and no interaction (AM-0 lifts asks; searches are never lifted; matching unchanged). Owner accepted the three open points as built (2026-11-20), recorded in spec §7.4. Integration merged again 2026-11-20; not landed.

## Next step
- Codex review 1 (2026-11-20): symlinked-workspace fix + lazy test tables done; built-in tools gap filed as #371; Glob path+pattern both checked kept (fail-safe, spec lists both). Re-review 1: an unresolvable workspace now fails closed for folder-less search rules. Re-review 2: retargeted workspace link → follow-up #374 (Fable, predates #284). Full set, land.

## Blockers/questions
- After landing: delete this worktree's cargo target dir (outside the checkout).

## Last verification
- 2026-11-19, after the AM-0 merge: typecheck ok; `agent-path-rules.test.ts` 28/28; `apps/finisherd/test/agent-*.test.ts` 102 files, 2779 passed, 7 skipped; full `apps/finisherd` 289 files, 4987 passed, 31 skipped; `node scripts/gates.mjs` 41/41 (fake CLIs, `fin`, `fin-jobhost` built into a per-worktree target dir).
