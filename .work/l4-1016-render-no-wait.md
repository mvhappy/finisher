# l4-1016-render-no-wait

Goal: #1016, cli_render render_no_wait_prints_job flaky on Windows (fixture ENCODER_HUNG; finisherd start timeout).
Status: fixture ENCODER_HUNG covered by integration's #982 FIXTURE_HANG_DEADLINE (600 s via hang_deadline()); branch's unwatched-fixture mechanism dropped. Branch keeps the finisherd start that waits on ready or exit, failing only at 600 s (STUCK_START). Opus review of the reconciliation: no blockers; its optional unbounded-start point taken.
Next step: land submit --lane l4 --remote home --task 1016; land wait.
Blockers/questions: none.
Last verification: worker2 Linux, 9acd4c3e6: cargo check fin-codecs+fin-workers (with/without fin-codecs/testing), fmt, clippy -D warnings (fin, fin-codecs, fin-workers), registry 18/18, fin-node build + build:test, cli_render 3/3 (20/20, FIN_REQUIRE_SERVER=1).
