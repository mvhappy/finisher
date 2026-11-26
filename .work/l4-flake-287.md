# l4-flake-287

Goal: #287, SIGSEGV in GPU test binaries (media_look, media_proxy, media_render, fin-compositor group) under load.
Status: done; cause is a Vulkan loader race between threads making and tearing down instances/devices; `Gpu` opens and drops are serialised per process. Ready for review and merge into sp4c-edit-breadth.
Next step: review, merge, close #287 citing the merge commit.
Blockers/questions: gpu.rs parallel_opens_land_on_one_adapter now queues its in-process opens (the Windows dGPU case it guards is across worker processes).
Last verification: stress (6 threads x 40 opens) 0 of 80 runs crashed (before 3 of 34); fin-compositor tests all pass; clippy -D warnings on fin-compositor and fin-workers --all-targets.
