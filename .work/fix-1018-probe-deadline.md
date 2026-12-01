# fix-1018-probe-deadline

Goal: #1018, a missed capability-probe deadline or a transient encoder open failure is not evidence of no capability (orch decisions 2026-12-01, c16833).

Status: deadline rule and review fixes pushed; open-failure rule (probe/open_failure.rs, retry in RETRY_BUDGET, rows unknown, provisional) pushed; not merged.

Next step: orch review of the open-failure rule; merge into sp4c-edit-breadth.

Blockers/questions:
- probe_mf (Windows only) not run here: a vendor MFT that never opens (#493) now answers provisional; the test accepts that with the exclusion.

Last verification: fin-codecs probe (new open-failure tests fail without the fix) and open_failure unit; fin-media caps_v2, export_choose, export_preflight; fin-workers media::caps/diag/encoder_quality, media_diag, self_sandbox_macos (release, test-hooks, FIN_REQUIRE_GPU=1); ×10 contention 5 rounds: 0 final none (was 15); clippy -D warnings; pnpm regen no drift; gates --fast.
