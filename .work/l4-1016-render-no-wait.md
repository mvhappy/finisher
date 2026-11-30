# l4-1016-render-no-wait

Goal: #1016, cli_render render_no_wait_prints_job flaky on Windows (fixture ENCODER_HUNG; finisherd start timeout).
Status: both causes fixed by design (software-only test fixture unwatched; server start waits on ready or exit); Opus review findings fixed (one dropped with reason: per-candidate watch).
Next step: Linux registry, media_render_t5 and cli_render under heavy; then land submit --lane l4 --remote home --task 1016.
Blockers/questions: none.
Last verification: Windows, 011a2b197, under 32 CPU burners: registry 3/3 (new test passes), cli_render 10/10 suites (15/15 each).
