# arch-d38-inputs (#327, arch D38: Tasks 2–5 of 2026-11-23-arch-job-inputs.md)

Goal: media jobs name inputs, a binding places them, `JobInputMaterialiser` seam in finisherd.
Stack: one branch, one commit per task; only the top merges into sp4c-edit-breadth (batch rule).

Status:
- Task 2 (fin-media types: InputName, JobInputs, InputBinding, manifest v2): done.
- Task 3 (fin-workers opens by name, `bound.rs`, replay binds from the job dir): done.
- Task 4 (fin-node: portable manifest, `materialise.rs`, napi `materialiseMediaInputs`): done.
- Task 5 (finisherd: `JobInputMaterialiser`, workerParams, no reads in extra): open.

Next step: Task 5 in finisherd (prepares no longer take roots; kinds must materialise).

Blockers/questions: none.

Last verification: fin-media lib + no_host_paths; fin-workers bin unit + media_* integration green;
media_relocate --ignored 6/7 (render byte compare flaky under parallel GPU load: Task 6).
