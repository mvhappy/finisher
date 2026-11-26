# fu-256-seccomp

## Goal
Issue #256: the held-back seccomp spec/comment edits (item 1, with #240's §7.3 AM-Q6 paragraph)
and full Claude Code / Codex sessions under the `agent` filter (item 3). Item 2 is the owner's.

## Status
- Item 1: spec 7 §7.3, §8.3, §25, revision 16; sandbox.ts, fin-errors agent.rs, status.rs; regen.
- Item 3: ignored tests in `crates/fin-sandbox/tests/linux_seccomp.rs` (real model turn).

## Next step
- Run the two session tests with `--ignored`; record the evidence in spec §25.4/§25.5.

## Blockers/questions
- Codex is not signed in on this host: its session test skips.

## Last verification
- none yet
