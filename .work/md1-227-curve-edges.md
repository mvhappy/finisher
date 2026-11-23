# md1-227-curve-edges (#227, RENDER-9)

## Goal
A range whose edge is not a whole sample (or is one off the 32-sample control grid) mixes the
full mix's slice bit for bit under a fade, crossfade side or keyframed gain/pan.

## Status
Fix done (owner accepted the A0 `09-ntsc` move with AUDIO_VERSION 5 → 6 and the corpus re-pin):
a range's plan keeps the full evaluation's gain and pan pieces that meet each item's span.

## Next step
Review, then merge into the integration branch.

## Open items
- Effect number segments are still cut at `preRoll.from` and `to`: a keyframed effect number
  whose piece crosses a fractional range edge there is read from rounded samples (MD1 files it).
- The wasm A0 runs (worklet Node run, wasm32-wasip1 under wasmtime) were not run here.

## Last verification
On the tree merged with the integration branch: cargo test -p fin-core (1123), fin-audio (156,
1 ignored), fin-media (235), fin-eval (87) all pass; clippy -D warnings on them clean; gates 49
of 50 before the merge (cargo deny advisories: the integration branch's url ignore, now merged;
cargo deny, a0 history and commit messages pass after it).
