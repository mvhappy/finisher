# p3-438-clihome

## Goal
#438: fin-sandbox tests/profiles.rs passes on Windows (no CLI home there, O10).

## Status
- CLI-home cases and their helpers gated to non-Windows; Windows' refusal is its own test, run on
  every host.

## Next step
- Codex review (usage limit until 2026-11-25 22:40 CET); land; close #438.

## Blockers/questions
- Review provider at its usage limit.

## Last verification
- Linux: profiles 20 ok, clippy clean. Windows: profiles 16 ok.
