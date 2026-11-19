# audit-m2: a folder-less path rule meets every workspace search (#284)

## Goal
- A path rule with no folder part (`password*`, `*.key`, `**/.env`, `*`) meets every search rooted at or inside the workspace; rules with a folder keep the at-or-inside-the-folder rule (owner, 2026-11-19).

## Status
- Fix, tests and spec §7.4 committed and pushed to `home audit-m2`; not landed.

## Next step
- After AM-0 (`sp7e2-am0b`) lands: merge integration, resolve `apps/finisherd/src/agent/path-rules.ts` (module docs "Searches"/"Lifts" bullets; the rest is in disjoint hunks), rerun agent tests and gates, land, close #284.
- Merge note (7E-2): AM-0 only changes how a remembered allow lifts a path-rule ask (resolved path in lift and card, every target covered), not Glob/Grep matching; expect a textual conflict only, keep both AM-0's lift logic and this search-matching change.

## Blockers/questions
- `apps/finisherd/src/agent/**` belongs to 7E-2 until AM-0 lands.
- For the owner: a `*`-less bare name (`tool:Read(.env)`) stays a single-path rule, so a remembered deny of a card's relative text never blocks every search.
- For the owner: a search rooted above the workspace does not meet a folder-less rule (the stated residual, as for folder rules).
- For the owner: `deny tool:Grep(password*)` (a `*` Grep rule on search text) now refuses every workspace Grep.

## Last verification
- 2026-11-19: `node scripts/check-typecheck.mjs` ok; `agent-path-rules.test.ts` 28/28 (3 red before the fix); `apps/finisherd/test/agent-*.test.ts` 97 files green (fake CLIs, `fin`, `fin-jobhost` built into a per-worktree target dir); `node scripts/gates.mjs` 41/41.
