# sp7g-e14-media

Goal: 7G Task 14, perception and render from a session, end to end (tests; call-site fixes only).

Status: tests written and passing (agent-media-session.test.ts 9, agent-tools-mutates.test.ts 6); no call-site fix needed.

Next step: run the frame/export assertions on a host with a GPU adapter (they skip here on GPU_UNAVAILABLE; FIN_REQUIRE_GPU=1 fails instead of skipping); then merge into the integration branch.

Blockers/questions: none. The wall time of a real 2-minute 160x90 render is unmeasured (no adapter on the build host).

Last verification: vitest agent-media-session x3 (9 pass), agent-jobs-modes, agent-tools-mutates; tsc finisherd clean; node scripts/gates.mjs 55 passed.
