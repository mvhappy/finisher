# l4-966-player-underrun

Goal: #966: player spec `plays_reel_60s_no_errors` fails on a loaded host on one 128-frame
(2.67 ms) audio underrun (`PREVIEW_STALLED {what: audio, reason: underrun}`).

Status: cause found and fixed in the product (not the threshold, not the test).
- Cause: the feeder's 200 ms open grace left out a ready proxy that took up to 0.7 s to open on
  a loaded host; it joined later with an empty ring: item silent 64–500 ms, then one underrun.
- Fix: setPlan waits for opening sources (≤ 2 s), not ones being made (notice `making`, proxies
  too); past 2 s `PREVIEW_STALLED {reason: source}`; late joins are handed over filled.

Review (fresh Opus): B1 late join waited on the shared pump (never settles while the playhead
ticks) → own-asset fill; B2 grace notice hid a later open failure → limiter keyed on cause;
no re-wait/re-notice on a later plan; no notice after close; tests for each (mutation-checked).

Next step: worker2 child (worker1 disk): player spec all projects, injected long underrun must
fail, loaded counts on final code, pnpm gates. Then delete this file; land submit.

Blockers/questions: none.

Last verification: preview vitest 368/368; typecheck clean; loaded chromium (load 6-35):
old feeder 10/12 runs one underrun, fixed 0/8.
