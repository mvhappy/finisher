# sp7g-c7-note

## Goal
Plan 7G Task 7 (Decision 17): `fin note <text>|-` and the `note` node (`agent.note`, session principals
only). Carries Task 6 (`fin context`, `fin budget`; reviewed, `.work/sp7g-c6-context.md`). Landing: #369.

## Status
- Implementation and tests committed (849f97b4, the backup's fixes); integration merged; never built.
- Codex review (2026-11-20): fixed and committed, not run: duplicate `parent` in agent-open.ts,
  agent.note sample payload, a stdin note cut inside a UTF-8 character is the size refusal.
- Fable decided the rest (record each "Design (2026-11-20)" line in the plan under Task 7):
  - A: `agent.note {projectId, text}` (frozen shape): `project_call` in note.rs, `resolve: PROJECT`
    in scopes-agent.ts, handler PROJECT_NOT_FOUND on another project; test `note_other_project_refused`.
  - B: no journal change (no node → trace path; the text is in the `fin note` tool call's args);
    drop journal-content.ts from Task 7's Files line.
  - C: rule stays `project.read` with no `kinds`; plain scope refusal first, as every RPC.
  - D: note file created via a new fin-node `createBeneath` (write twin of `readBeneath`,
    fin-probe open.rs: openat2 RESOLVE_BENEATH|NO_SYMLINKS, no-follow walk, Windows final-path);
    no path-based unlink on a failed append; Rust + TS link tests.
- Optional: idle test with two runs + a never-run session; subscribe before the write.

## Next step
- Implement A and D test-first, record A-D in the plan (and spec 7's note section), build fin-node
  (+ build:test), run note/context tests, regenerate registry.json, full set incl. sandbox:suite
  (Task 6 never ran it), re-review, land last.

## Blockers/questions
- Owner decision (2026-11-20): a note with no run keeps `INVALID_REQUEST {reason: noRun}`.

## Last verification
- none yet
