# d51-t3b-class: D51 Task 3b, an optional `class` on the wire (#323, #704)

Goal: plan `docs/superpowers/plans/2026-11-23-arch-errors.md` Task 3b. Server stamps `class` from
its catalogue row; readers use it only for a code they do not know; unknown class or none is
`internal`.

Status: built and verified; steps 3b.1-3b.4 ticked, As built written. Waiting for review and the
merge into `sp4c-edit-breadth` (not done by this branch).

Next step: review (#704 covers D51 Batch B and Task 3b), then merge.

Blockers/questions: none.

Last verification (2026-11-25, after merging sp4c-edit-breadth): finisherd strict-errors,
protocol, http-front, media-http, jobs-stored-shapes, jobs-rpc (98 tests) and plugins-errors,
plugins-commands, console, console-protocol, agent-session, agent-console (81) green; preview
82 passed; contracts 208 passed; `FIN_REQUIRE_SERVER=1 cargo test -p fin` 824 passed, 0 failed;
`cargo test -p fin-core` 1631 passed; clippy -D warnings clean on fin-core, fin, fin-media,
fin-workers, fin-node; tsc clean (finisherd, contracts, preview); regen no diff;
check-registry exit 0; gates 57/57.
