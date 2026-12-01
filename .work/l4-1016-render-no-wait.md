# l4-1016-render-no-wait

Goal: #1016, cli_render render_no_wait_prints_job flaky on Windows (fixture ENCODER_HUNG; finisherd start timeout).
Status: (a) fixture ENCODER_HUNG covered by integration's #982 FIXTURE_HANG_DEADLINE; (b) start wait covered by integration's #1022/#1031 HANG_GUARD (300 s). Branch keeps only the 30 s slow-start notice to stderr in crates/fin/tests/support.
Next step: land submit --lane l4 --remote home --task 1016; land wait.
Blockers/questions: none.
Last verification: worker2 Linux, 2fefe0b68: fin-node build + build:test, fmt -p fin, clippy -p fin --all-targets -D warnings, cli_render 3/3 (20/20, FIN_REQUIRE_SERVER=1). Earlier at 9acd4c3e6: fin-codecs/fin-workers check +-testing, clippy, registry 18/18.
