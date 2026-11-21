# arch-406-codex-probe-cwd
Goal: #406, agent-codex-probe host_launch_cwd failed (also alone) on a loaded host.
Status: cause found: the test copied fake-codex unguarded (ENOENT where it is not built); load-independent (30/30 loaded). Fixed: launch-planning tests use a temp path.
Next step: full set, Codex review, land.
Blockers/questions: none.
Last verification: agent-codex-probe with fake hidden 7 pass/0 fail, FIN_REQUIRE_SERVER=1 2/2, fake present 31 pass.
