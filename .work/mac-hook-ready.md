# mac-hook-ready

Goal: #189 macOS hook row: `(Profile::Hook, Os::Macos)` in `fin_sandbox::status::READY`, plus
the e2e launcher assertion off Linux and a macOS `fin` hook under Seatbelt.

Status:
- #190 met: the launcher no longer walks every descriptor below RLIMIT_NOFILE on macOS; a
  blocking hook under Seatbelt starts in p95 53.0 ms (spec 7 §27.6).
- Integration merged again (Linux `hook` and `worker` rows kept beside the macOS row).

Next step: re-run the functional checks on the merge, review, land.

Blockers/questions: none.

Last verification (the Mac, macOS 27.0.1): hook start 200 runs p50/p95/p99 50.4/53.0/55.2 ms
under Seatbelt (28.1/30.5/31.1 direct); launcher_macos 1 passed; clippy (fin-sandbox) clean.
