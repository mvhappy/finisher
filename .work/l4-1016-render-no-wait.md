# l4-1016-render-no-wait

Goal: #1016, cli_render render_no_wait_prints_job flaky on Windows (fixture ENCODER_HUNG; finisherd start timeout).
Status: both causes fixed by design (software test fixture unwatched; server start waits on ready or exit). Not reproduced in ~150 PC runs (idle, 32 CPU burners, a build loop, fresh exe, rebuild-then-suite, after escape_windows).
Next step: registry + cli_render on worker1 under heavy; 10 loaded cli_render suites on the PC; Opus review; land submit --task 1016.
Blockers/questions: none.
Last verification: none yet on the fix.
