# a-189-sandbox-ready

Goal: #189 (7C Task 16): fill `fin_sandbox::status::READY` for the rows the cross-platform evidence supports.

Status:
- macOS 27 and Linux (kernel 6.8) suites all pass at 021103ad2; READY unchanged (all rows confirmed).
- Windows hook: two p3b runs miss #190 (p95 229.5, 187.9 ms); row stays off. Recorded in status.rs, tests/status.rs, spec 7 §25.3/§27.6.
- spawner_linux: node case resolved by process.execPath (mise shim fix).

Next step: report to lane a (no land submit here).

Blockers/questions:
- Owner: does `hook` stay on by default on macOS (#189)? Not decided here.

Last verification: 9946397cb: gates 66/66, land-plan 43/43, fin-errors 36/36 (macOS); suites on #189 c20952.
