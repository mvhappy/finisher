# p3-446-reaper

## Goal
#446: reaper_linux signals test passes whatever signal dispositions the test run inherits.

## Status
- Cause: a background job of a non-interactive shell starts with SIGINT/SIGQUIT ignored; exec
  keeps it and sh cannot trap an ignored signal. The launcher test commands reset them.

## Next step
- Codex review (limit until 2026-11-25 22:40 CET); land; close #446.

## Blockers/questions
- Review provider at its usage limit.

## Last verification
- Linux, run as a background job: reaper_linux 6, launcher 5, namespace_linux 10 ok (before:
  signals test failed 120/120 that way, passed in the foreground).
- macOS 27 (a4b499d77): clippy clean; reaper_macos 9 ok, foreground and as a background job.
