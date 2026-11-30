# fix-1018-probe-deadline

Goal: #1018, a missed capability-probe deadline is not evidence of no capability (orch decision 2026-12-01).

Status: implemented and pushed for review; not merged.

Next step: orch review; merge into sp4c-edit-breadth.

Blockers/questions:
- Decision needed: VideoToolbox's clip open fails under contention (`quality` property, status -12900) and is recorded as a final `none` (#1018 comment 16810). Not covered by the deadline decision.

Last verification: fin-codecs tests; fin-workers media_diag, self_sandbox_macos, encoder_quality/caps/diag units (release, test-hooks, FIN_REQUIRE_GPU=1); clippy -D warnings; gates --fast; 5 loaded rounds x1 pass.
