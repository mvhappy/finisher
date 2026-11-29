# p5-7f-t14-advisory-lapse

Goal: 7F Task 14 (#980, OD1): an advisory plugin handler (`onTimeout: allow`) on an event other than PreMerge/PreRender lapses with a notice while its plugin is crashLoop/revoked (server-wide or the event's project's loop); guards, `unreadable` and `storeMissing` keep blocking.

Status: failing tests in `apps/finisherd/test/plugins-hooks-closed.test.ts`; engine change next.

Next step: lapse in `hooks/engine.ts` #chain when `r.closed` is crashLoop|revoked and `!failsClosed`; docs (fc §4.6 part 1, §6.5; spec 7 §9.2, §27.4a).

Blockers/questions: none.

Last verification: none yet.
