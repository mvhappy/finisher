# l4-1016-render-no-wait

Goal: #1016, cli_render render_no_wait_prints_job flaky on Windows (fixture ENCODER_HUNG; finisherd start timeout).
Status: (a) fixture ENCODER_HUNG covered by integration's #982 FIXTURE_HANG_DEADLINE; (b) start wait covered by integration's #1022/#1031 HANG_GUARD (300 s). Branch keeps only the 30 s slow-start notice to stderr in crates/fin/tests/support.
Next step: verify (fmt, clippy -p fin, cli_render 3x), resubmit land --task 1016.
Blockers/questions: none.
Last verification: worker2 Linux, 9acd4c3e6: cargo check fin-codecs+fin-workers (with/without fin-codecs/testing), fmt, clippy -D warnings (fin, fin-codecs, fin-workers), registry 18/18, fin-node build + build:test, cli_render 3/3 (20/20, FIN_REQUIRE_SERVER=1).
