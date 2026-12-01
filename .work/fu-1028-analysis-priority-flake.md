# fu-1028-analysis-priority-flake

Goal: #1028 — analysis-stage tests hold the caught analysis on a test-released gate, not a timed sleep.

Status:
- Probe fixture: `release` without `sleepMs` holds until the file exists. Rig: `holding(name)` replaces `sleeping(ms, release)`.
- Used in finding 5, disable_mid_job_spends_no_attempt (was 20 s) and reregister_resumes_rows (was 15 s): each acts on a job it assumes still runs.
- Base already had b7ff7ee52 (finding 5 at `sleeping(T=120 s)`); the failing run's branch lacked it.
- Repro ready in archive/1028 (old: 1 s windows, both: 2 s delay before the act). Not yet run.

Next step: after #1027 frees the target dir: `node scripts/dev/target-handoff.mjs`, heavy fin-node `build:test`, repro 3x old/new, file 10x FIN_STRICT_TIMING=1, finisherd typecheck, gates; comment on #1028.

Blockers/questions: worker2 heavy lock (other lanes' land-check/verify jobs).

Last verification: none yet.
