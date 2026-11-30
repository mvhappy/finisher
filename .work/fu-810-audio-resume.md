# fu-810-audio-resume

## Goal
#810, spec 6 §30.7: stop Chromium's audio stepping later than `getOutputTimestamp` after each
`AudioContext.resume()` by not suspending on every pause. Stacked on fu-810-canvas-lag.

## Status
- Built: pause holds the worklet and keeps the context running; suspend after 25 s held or on
  page hide; re-anchor after a resume and on an output-device change.
- Harness: per-run latencies and timestamp offset in page.json; S − H step rows; `--resumes N`
  and `--suspend` on the glass run.

## Next step
- On the Mac: Chromium glass at 30 fps on this head (plain, `--resumes 60`, and `--runs 4
  --pause-ms 26000`), and the `pmset -g assertions` check; record them in spec 6 §30.7.

## Blockers/questions
- None.

## Last verification
- See the branch head's commit message.
