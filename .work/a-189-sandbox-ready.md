# a-189-sandbox-ready

Goal: #189 (7C Task 16): fill `fin_sandbox::status::READY` for the rows the cross-platform evidence supports.

Status:
- macOS: fin-sandbox tests, sandbox:suite, e2e hooks running (expect all four rows confirmed).
- Linux: same suites to run on the Linux build host (rows confirmed only).
- Windows: hook row needs p3b's Windows 11 run; worker waits on #870 (lane b); agent stays off (owner).

Next step: Linux run; send p3b the Windows hook recipe at the pushed SHA.

Blockers/questions:
- Owner: does `hook` stay on by default on macOS (#189 body)? Not decided here.
- Windows hook: last run p95 167.5 ms vs #190's 100 ms; no launcher speed-up has landed since.

Last verification: none yet on this branch.
