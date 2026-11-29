# l4-966-player-underrun

Goal: #966: player spec `plays_reel_60s_no_errors` fails on a loaded host on one 128-frame
(2.67 ms) audio underrun (`PREVIEW_STALLED {what: audio, reason: underrun}`).

Status: reading the code; harness build running.
- Product side: worklet.ts `#watch` raises a stall for any fresh underrun (spec Decision 14,
  "underruns are never silent"); a 2.7 ms gap is an audible click, so the notice is right → (b).
- Spec 6 §29 (player row of `plays_reel_60s_no_errors`) records a real one-quantum underrun bug
  (bccfad10b): the strict check must stay under FIN_STRICT_TIMING=1.

Next step: reproduce (chromium alone, then under bounded load), count PREVIEW_STALLED.

Blockers/questions: none.

Last verification: none yet.
