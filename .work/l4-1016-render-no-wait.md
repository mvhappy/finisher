# l4-1016-render-no-wait

Goal: #1016, cli_render render_no_wait_prints_job flaky on Windows (fixture ENCODER_HUNG; finisherd start timeout).
Status: fixture ENCODER_HUNG is covered by integration's #982 FIXTURE_HANG_DEADLINE (600 s via hang_deadline()); this branch's unwatched-fixture mechanism is dropped. The branch keeps only the server start that waits on ready or exit (crates/fin/tests/support).
Next step: verify (fin-codecs registry, cli_render 3x FIN_REQUIRE_SERVER=1, clippy/fmt), Opus review, then land submit --lane l4 --remote home --task 1016.
Blockers/questions: none.
Last verification: Windows, 011a2b197 (before the reconciliation), under 32 CPU burners: cli_render 10/10 suites.
