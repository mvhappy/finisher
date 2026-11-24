# arch-d38-inputs (#327, arch D38: Tasks 2–5 of 2026-11-23-arch-job-inputs.md)

Goal: media jobs name inputs, a binding places them, `JobInputMaterialiser` seam in finisherd.
Stack: one branch, one commit per task; only the top merges into sp4c-edit-breadth (batch rule).

Status:
- Tasks 2–4 (fin-media types, fin-workers by name, fin-node materialiser): done.
- Task 5 (finisherd seam, workerParams, grants host-only): done; independent review pending.

Next step: review of the whole stack (home/sp4c-edit-breadth...arch-d38-inputs), fix findings.

Blockers/questions: none. Do not merge into sp4c-edit-breadth (the lead merges).

Last verification: see the latest commit message; media_relocate --ignored 6/7 (render byte
compare flaky under parallel GPU load: Task 6).
