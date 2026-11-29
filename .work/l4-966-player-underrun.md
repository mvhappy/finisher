# l4-966-player-underrun

Goal: #966: player spec `plays_reel_60s_no_errors` fails on a loaded host on one 128-frame
(2.67 ms) audio underrun (`PREVIEW_STALLED {what: audio, reason: underrun}`).

Status: cause found and fixed in the product (not the threshold, not the test).
- Cause: the feeder's 200 ms open grace left out a ready proxy that took up to 0.7 s to open on
  a loaded host; it joined later with an empty ring: item silent 64–500 ms, then one underrun.
- Fix: setPlan waits for opening sources (≤ 2 s), not ones being made (notice `making`, proxies
  too); past 2 s `PREVIEW_STALLED {reason: source}`; late joins are handed over filled.

Next step: finish interleaved before/after counts; injected long underrun must still fail;
review; delete this file; land submit.

Blockers/questions: none.

Last verification: preview vitest 365/365; typecheck clean; loaded runs before 6/8 underrun.
