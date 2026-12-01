# fix-1018-probe-deadline

Goal: #1018, a missed capability-probe deadline is not evidence of no capability (orch decision 2026-12-01).

Status: review findings B1, S1–S3, N1–N6 fixed and pushed; not merged.

Next step: orch re-review of the fixes; merge into sp4c-edit-breadth.

Blockers/questions:
- Decision needed: VideoToolbox's clip open fails under contention (`quality` property, status -12900) and is recorded as a final `none` (#1018 comment 16810). Not covered by the deadline decision.

Last verification: fin-codecs probe (B1, S2 tests fail without the fix); fin-media caps_v2, export_choose, export_preflight; fin-workers media::caps/diag/encoder_quality units, media_diag, self_sandbox_macos (release, test-hooks, FIN_REQUIRE_GPU=1); clippy -D warnings (fin-codecs testing, fin-media, fin-core, fin-workers incl. test-hooks); pnpm regen no drift; gates --fast.
