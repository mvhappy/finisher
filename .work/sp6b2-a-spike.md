# sp6b2-a-spike (6B-2 Batch A: Task 3, software spike)

Goal: Task 3 of the 6B-2 plan (revision 3): parse VP9 vectors and SVT-AV1 clips through the trimmed cros-codecs copy on one session thread, measure the porting cost, fill DXVA_PicParams_VP9/AV1, record the gaps.
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md (revision 3).

Status: spike done, go on (1)-(3); record in TASKS.md under the Batch A line, Task 3 ticked.
Next step: the controller folds the proposed refinements (TASKS.md record, last bullet) into plan revision 4 before Batch B; Task 4 (Windows bench) starts from this head.
Blockers/questions: none. Open for Task 4: VP9 interp_filter enumeration in DXVA (needs a fixed-filter inter frame).
Last verification: spike run 2026-11-18: 16/16 VP9 vectors match their .md5 frame counts, 4 SVT-AV1 clips parse clean, DXVA struct layouts equal a MinGW-w64 dxva.h build; no workspace code changed.
