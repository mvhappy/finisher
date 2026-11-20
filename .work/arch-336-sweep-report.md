# arch-336-sweep-report

- Goal: #336, decide the lifetime of ended holders' plugin data: start-only removal kept, cost accepted, the start logs what it removed.
- Status: decided (plan Task 3, plugins spec §5.1); code + tests in `plugins/host/plugin-data.ts`; `processes.ts` (parked file): one changed call and its import only.
- Next step: full set, Codex review, land, close #336.
- Blockers/questions: none.
- Last verification: plugins-data, plugins-authority, plugins-host-family 57/57.
