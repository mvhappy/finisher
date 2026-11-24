# arch-d38-inputs (#327, arch D38: Tasks 2–5 of 2026-11-23-arch-job-inputs.md)

Goal: media jobs name inputs, a binding places them, `JobInputMaterialiser` seam in finisherd.
Stack: one branch, one commit per task; only the top merges into sp4c-edit-breadth (batch rule).

Status:
- Tasks 2–4 (fin-media types, fin-workers by name, fin-node materialiser): done.
- Task 5 (finisherd seam, workerParams, grants host-only): done; reviewed, findings fixed.

Next step: the lead merges the stack; Tasks 6–7 (un-ignore media_relocate, specs) after.
Open (follow-up issue): seam tests for cancel-during-prepare release and crash between collect
and onSucceeded; look/preview bind roots via rootsOf (others via onBranch).

Blockers/questions: none. Do not merge into sp4c-edit-breadth (the lead merges).

Last verification: see the latest commit message; media_relocate --ignored 6/7 (render byte
compare flaky under parallel GPU load: Task 6).
