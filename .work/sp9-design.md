# sp9-design

## Goal
Sub-project 9 (frontend and Electron): design spec, then implementation plan, then task issues and lanes.
No code before the owner approves the plan.

## Status
- Spec draft 2 at `docs/specs/2026-12-05-sub-project-9-frontend-design.md`; owner decisions O1–O16 recorded.
- One independent review done (20 findings, all answered in draft 2; spec §18).

## Next step
- Owner approves the spec, or sends changes.
- On approval: apply the amendments of spec §17 to the parent specs in this branch, then land the docs.
- Then write the plan under `docs/superpowers/plans/` (M0–M5 of spec §15) and get it approved.

## Blockers/questions
- Owner: spec §16 questions 1–3 (arm64 targets; content-language field; server-frame stream design).
- Owner: which model reviews this sub-project's work (the brief names two reviewers and also "only Fable").
- Plan, with 8K's lane: the three `ClientContext` questions of fc §5.4 (spec §6.4).

## Last verification
- Docs only. Commit-message and file-size checks run on the branch; no build or test applies.
