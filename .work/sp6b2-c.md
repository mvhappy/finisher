# sp6b2-c (6B-2 Batch C: Tasks 9 and 10)

Goal: Task 9 (libvpx VP9 decode on Linux), then Task 10 (Linux probe rows and codecPlugin guidance).
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md (revision 5 on the plan branch; this branch carries revision 4).

Status: Tasks 9 and 10 done and verified on Linux x86_64; ready for the coordinator to integrate.
Next step: none on this branch.
Blockers/questions: none.
Open: aarch64 libvpx config generated with a host-gcc stand-in; not built or tested.
Open: integration's check-eval-fixtures.mjs refuses committed media (the VP9 vectors); owner decides how they are kept.
Last verification (11-19, x86_64 Linux): fin-codecs probe 15/15; fin-media caps_v2 + export_choose; fin-workers all (FIN_GPU=software FIN_REQUIRE_GPU=1); fin cli_look_online 9/9 (FIN_REQUIRE_SERVER=1); finisherd media-look + media-proxy 47/47; fmt; clippy -D warnings; gates 42/42; test:gates 560/560; finisherd typecheck.
