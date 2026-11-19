# sp6b2-b6 (6B-2 Batch B: Task 6, the VP9 state machine)

Goal: Task 6 of the 6B-2 plan (revision 5): `stateless::vp9` (reference slots, refresh flags,
show-existing, superframes, intra-only and resync, size changes and reference scaling, profiles
0/2, `PictureDesc::Vp9`, `use_prev_frame_mvs`), tested over the libvpx vectors.
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md

Status: implemented and green; merges into sp6b2-b beside Task 7 (AV1, separate files).
Next step: coordinator review, then merge into sp6b2-b.
Blockers/questions: none.
Open: the plan file on sp6b2-b is still revision 4; revision 5 lives on sp6b2 (merge brings it).
Open: Task 12 builds `Vp9Machine` with `Vp9Options { ref_scaling }` from the D3D11VA caps.
Open: a VP9 size increase while references are held is `refScaling` (Cx::alloc); not
  exercised by any committed vector or on the bench.
Last verification: see the commit message.
