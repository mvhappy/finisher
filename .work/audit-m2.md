# audit-m2: a folder-less path rule meets every workspace search (#284)

## Goal
- A path rule with no folder part (`password*`, `*.key`, `**/.env`, `*`) meets every search rooted at or inside the workspace; rules with a folder keep the at-or-inside-the-folder rule (owner, 2026-11-19).

## Status
- Fix, tests and spec §7.4 done; AM-0 (`home/sp4c-edit-breadth` at `fcd5d7b1`) merged in with no conflict and no interaction (AM-0 lifts asks; searches are never lifted; matching unchanged). Pushed to `home audit-m2`; not landed.

## Next step
- Fresh review of the branch; then land on integration (the landing merge deletes this file) and close #284 citing the merge commit.

## Blockers/questions
- For the owner: a `*`-less bare name (`tool:Read(.env)`) stays a single-path rule, so a remembered deny of a card's relative text never blocks every search.
- For the owner: a search rooted above the workspace does not meet a folder-less rule (the stated residual, as for folder rules).
- For the owner: `deny tool:Grep(password*)` (a `*` Grep rule on search text) now refuses every workspace Grep.
- After landing: delete this worktree's cargo target dir (outside the checkout).

## Last verification
- 2026-11-19, after the AM-0 merge: typecheck ok; `agent-path-rules.test.ts` 28/28; `apps/finisherd/test/agent-*.test.ts` 102 files, 2779 passed, 7 skipped; full `apps/finisherd` 289 files, 4987 passed, 31 skipped; `node scripts/gates.mjs` 41/41 (fake CLIs, `fin`, `fin-jobhost` built into a per-worktree target dir).
