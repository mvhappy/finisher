# arch-319-read-stamp

Goal: plan 2026-11-23-arch-client-additions Task 2 (#319, arch D50/D41): ClientContext `branch?`/`rev?`, `read at` and "moved since" lines; head read only for a branch the caller and the session may read.
Status: implemented, targeted tests green; awaiting coordinator review and merge.
Next step: coordinator review; merge into sp4c-edit-breadth; close #319 citing the merge.
Blockers/questions:
- "Session's reach" taken as reach.ts's read reach (a branch of the session's project); owner may want the write subtree instead (would drop the moved line for `main`).
- No server-level rpc test of the wiring (no native addon on this host); agent-rpc.test.ts not run.
Last verification: vitest client-context (contracts) + agent-client-context: 44/44 pass (scratch config, globalSetup cli-homes only); finisherd typecheck clean.
