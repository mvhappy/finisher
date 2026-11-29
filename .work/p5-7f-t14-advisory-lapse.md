# p5-7f-t14-advisory-lapse

Goal: 7F Task 14 (#980, OD1): an advisory plugin handler (`onTimeout: allow`) on an event other than PreMerge/PreRender lapses with a notice while its plugin is crashLoop/revoked (server-wide or the event's project's loop); guards, `unreadable` and `storeMissing` keep blocking.

Status: fix and docs committed; merge of home/sp4c-edit-breadth, gates and e2e hooks next.

Next step: merge home/sp4c-edit-breadth, `node scripts/gates.mjs`, `pnpm e2e -- hooks`, push.

Blockers/questions: none.

Last verification: plugins-hooks-closed 13/13 (7 failed before the fix), neighbours 161/161, pnpm -r typecheck ok.
